use serde::{Deserialize, Serialize};

use super::{BranchSettings, ConversationBranch, Dialect, Language, User, UserState};

/// Version identifier for User schema
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UserVersion {
    V1,
    #[default]
    V2Admin,
}

/// Version identifier for UserState schema
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UserStateVersion {
    V1,
    V2ScoredItems,
    V3LanguageLevels,
    V4BranchSettings,
    V5PronunciationText,
    V6BranchActivities,
    V7TurkishMalaySwahili,
    V8Persian,
    V9SaveRevision,
    V10Mandarin,
    V11ZuluXhosa,
    V12Vietnamese,
    V13Thai,
    #[default]
    V14Portuguese,
}

pub type UserStateV1 = UserState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserV1Data {
    pub id: uuid::Uuid,
    pub username: String,
    pub email: String,
}

pub const CURRENT_USER_VERSION: UserVersion = UserVersion::V2Admin;
pub const CURRENT_USER_STATE_VERSION: UserStateVersion = UserStateVersion::V14Portuguese;

/// Generic wrapper for versioned data stored in sled
/// Stores the version enum and raw JSON data separately.
/// On load, the version determines which type to deserialize the data into.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionedData<V> {
    pub version: V,
    pub data: serde_json::Value,
}

impl<V: Default> VersionedData<V> {
    /// Create a new VersionedData wrapper with the default version
    pub fn new(data: serde_json::Value) -> Self {
        Self {
            version: V::default(),
            data,
        }
    }

    /// Create a VersionedData wrapper with an explicit version
    pub fn with_version(version: V, data: serde_json::Value) -> Self {
        Self { version, data }
    }
}

/// Migration function type for UserState JSON migrations
pub type UserStateMigrationFn = fn(serde_json::Value) -> serde_json::Value;

/// A single atomic migration step
pub struct UserStateMigrationStep {
    pub from: UserStateVersion,
    pub to: UserStateVersion,
    pub forward: UserStateMigrationFn,
    pub backward: UserStateMigrationFn,
}

/// Registry of all UserState migrations - each entry is an atomic step
pub const USER_STATE_MIGRATIONS: &[UserStateMigrationStep] = &[
    UserStateMigrationStep {
        from: UserStateVersion::V1,
        to: UserStateVersion::V2ScoredItems,
        forward: v1_to_v2_forward,
        backward: v1_to_v2_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V2ScoredItems,
        to: UserStateVersion::V3LanguageLevels,
        forward: v2_to_v3_forward,
        backward: v2_to_v3_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V3LanguageLevels,
        to: UserStateVersion::V4BranchSettings,
        forward: v3_to_v4_forward,
        backward: v3_to_v4_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V4BranchSettings,
        to: UserStateVersion::V5PronunciationText,
        forward: v4_to_v5_forward,
        backward: v4_to_v5_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V5PronunciationText,
        to: UserStateVersion::V6BranchActivities,
        forward: v5_to_v6_forward,
        backward: v5_to_v6_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V6BranchActivities,
        to: UserStateVersion::V7TurkishMalaySwahili,
        forward: v6_to_v7_forward,
        backward: v6_to_v7_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V7TurkishMalaySwahili,
        to: UserStateVersion::V8Persian,
        forward: v7_to_v8_forward,
        backward: v7_to_v8_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V8Persian,
        to: UserStateVersion::V9SaveRevision,
        forward: v8_to_v9_forward,
        backward: v8_to_v9_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V9SaveRevision,
        to: UserStateVersion::V10Mandarin,
        forward: v9_to_v10_forward,
        backward: v9_to_v10_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V10Mandarin,
        to: UserStateVersion::V11ZuluXhosa,
        forward: v10_to_v11_forward,
        backward: v10_to_v11_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V11ZuluXhosa,
        to: UserStateVersion::V12Vietnamese,
        forward: v11_to_v12_forward,
        backward: v11_to_v12_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V12Vietnamese,
        to: UserStateVersion::V13Thai,
        forward: v12_to_v13_forward,
        backward: v12_to_v13_backward,
    },
    UserStateMigrationStep {
        from: UserStateVersion::V13Thai,
        to: UserStateVersion::V14Portuguese,
        forward: v13_to_v14_forward,
        backward: v13_to_v14_backward,
    },
];

// ============ V1 → V2 Migration Functions ============

fn v1_to_v2_forward(mut data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V1→V2 migration: starting forward migration");
    wrap_learning_items_in_conversation_history(&mut data);
    data
}

fn v1_to_v2_backward(mut data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V1→V2 migration: starting backward migration");
    unwrap_learning_items_in_conversation_history(&mut data);
    data
}

fn wrap_learning_items_in_conversation_history(data: &mut serde_json::Value) {
    let Some(history) = data
        .get_mut("conversation_history")
        .and_then(|v| v.as_array_mut())
    else {
        tracing::debug!("V1→V2 migration: no conversation_history found");
        return;
    };

    tracing::debug!("V1→V2 migration: processing {} messages", history.len());
    let mut wrapped_count = 0;

    for agent_response in history.iter_mut().filter_map(agent_response_mut) {
        wrap_items_with_scores(agent_response);
        wrapped_count += 1;
    }

    tracing::debug!(
        "V1→V2 migration: wrapped items in {} agent messages",
        wrapped_count
    );
}

fn agent_response_mut(msg: &mut serde_json::Value) -> Option<&mut serde_json::Value> {
    // Path: msg["content"]["AgentMessage"]["content"] = AgentResponse
    msg.get_mut("content")
        .and_then(|c| c.get_mut("AgentMessage"))
        .and_then(|am| am.get_mut("content"))
}

fn unwrap_learning_items_in_conversation_history(data: &mut serde_json::Value) {
    let history = match data
        .get_mut("conversation_history")
        .and_then(|v| v.as_array_mut())
    {
        Some(h) => h,
        None => {
            tracing::debug!("V2→V1 migration: no conversation_history found");
            return;
        }
    };

    tracing::debug!("V2→V1 migration: processing {} messages", history.len());

    for msg in history {
        // Path: msg["content"]["AgentMessage"]["content"] = AgentResponse
        if let Some(agent_response) = msg
            .get_mut("content")
            .and_then(|c| c.get_mut("AgentMessage"))
            .and_then(|am| am.get_mut("content"))
        {
            unwrap_items_from_scores(agent_response);
        }
    }
}

fn wrap_items_with_scores(response: &mut serde_json::Value) {
    for field in ["mistakes", "explained", "translated", "exploratory"] {
        if let Some(items) = response.get_mut(field).and_then(|v| v.as_array_mut()) {
            if items.is_empty() {
                continue;
            }
            tracing::debug!("V1→V2 migration: wrapping {} {} items", items.len(), field);
            let wrapped: Vec<serde_json::Value> = items
                .drain(..)
                .map(|item| serde_json::json!([item, 0]))
                .collect();
            *items = wrapped;
        }
    }
}

fn unwrap_items_from_scores(response: &mut serde_json::Value) {
    for field in ["mistakes", "explained", "translated", "exploratory"] {
        if let Some(items) = response.get_mut(field).and_then(|v| v.as_array_mut()) {
            let unwrapped: Vec<serde_json::Value> = items
                .drain(..)
                .filter_map(|tuple| tuple.as_array().and_then(|arr| arr.first().cloned()))
                .collect();
            *items = unwrapped;
        }
    }
}

// ============ V2 → V3 Migration Functions ============

fn v2_to_v3_forward(mut data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V2→V3 migration: starting forward migration");
    convert_dialect_levels_to_v3(&mut data);
    data
}

fn v2_to_v3_backward(mut data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V3→V2 migration: starting backward migration");
    convert_dialect_levels_to_v2(&mut data);
    data
}

fn convert_dialect_levels_to_v3(data: &mut serde_json::Value) {
    let dialect_levels = match data
        .get_mut("dialect_levels")
        .and_then(|v| v.as_array_mut())
    {
        Some(dl) => dl,
        None => {
            tracing::debug!("V2→V3 migration: no dialect_levels found");
            return;
        }
    };

    tracing::debug!(
        "V2→V3 migration: processing {} dialect_levels",
        dialect_levels.len()
    );

    for entry in dialect_levels.iter_mut() {
        if let Some(level_str) = entry.get("level").and_then(|v| v.as_str()) {
            let dialect_id = entry.get("dialect").and_then(|v| v.as_str());
            let is_japanese = dialect_id.is_some_and(|d| d.starts_with("japanese"));
            let new_level = convert_level_string_to_v3(level_str, is_japanese);
            entry["level"] = new_level;
        }
    }
}

fn convert_level_string_to_v3(level_str: &str, is_japanese: bool) -> serde_json::Value {
    let cefr_level = match level_str {
        "A1" => "A1",
        "A2" => "A2",
        "B1" => "B1",
        "B2" => "B2",
        "C1" => "C1",
        "C2" => "C2",
        _ => "B1",
    };

    if is_japanese {
        let jlpt = match cefr_level {
            "A1" => "N5",
            "A2" => "N4",
            "B1" => "N3",
            "B2" => "N2",
            "C1" | "C2" => "N1",
            _ => "N3",
        };
        serde_json::json!({ "Jlpt": jlpt })
    } else {
        serde_json::json!({ "Cefr": cefr_level })
    }
}

fn convert_dialect_levels_to_v2(data: &mut serde_json::Value) {
    let dialect_levels = match data
        .get_mut("dialect_levels")
        .and_then(|v| v.as_array_mut())
    {
        Some(dl) => dl,
        None => {
            tracing::debug!("V3→V2 migration: no dialect_levels found");
            return;
        }
    };

    for entry in dialect_levels.iter_mut() {
        if let Some(level_obj) = entry.get("level") {
            let level_str = extract_level_from_v3(level_obj);
            entry["level"] = serde_json::Value::String(level_str);
        }
    }
}

fn extract_level_from_v3(level_obj: &serde_json::Value) -> String {
    if let Some(cefr) = level_obj.get("Cefr").and_then(|v| v.as_str()) {
        return cefr.to_string();
    }
    if let Some(jlpt) = level_obj.get("Jlpt").and_then(|v| v.as_str()) {
        return match jlpt {
            "N5" => "A1",
            "N4" => "A2",
            "N3" => "B1",
            "N2" => "B2",
            "N1" => "C1",
            _ => "B1",
        }
        .to_string();
    }
    "B1".to_string()
}

// ============ V3 → V4 Migration Functions ============

fn v3_to_v4_forward(mut data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V3→V4 migration: starting forward migration");
    add_settings_to_branches(&mut data);
    remove_settings_from_root(&mut data);
    data
}

fn v3_to_v4_backward(mut data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V4→V3 migration: starting backward migration");
    extract_settings_from_branches(&mut data);
    remove_settings_from_branches(&mut data);
    data
}

fn add_settings_to_branches(data: &mut serde_json::Value) {
    let formality = value_or(data, "formality", serde_json::json!("informal"));
    let teaching_mode = value_or(data, "teaching_mode", serde_json::json!("immersive"));
    let language_options = value_or(data, "language_options", serde_json::json!({}));
    let dialect_levels = data
        .get("dialect_levels")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let Some(branches) = data.get_mut("branches").and_then(|v| v.as_array_mut()) else {
        tracing::debug!("V3→V4 migration: no branches found");
        return;
    };

    tracing::debug!("V3→V4 migration: processing {} branches", branches.len());

    for branch in branches {
        let dialect = branch.get("dialect").and_then(|v| v.as_str()).unwrap_or("");
        let level = find_level_for_dialect(&dialect_levels, dialect);

        branch["settings"] = serde_json::json!({
            "formality": formality,
            "teaching_mode": teaching_mode,
            "language_level": level,
            "language_options": language_options.clone()
        });
    }
}

fn find_level_for_dialect(
    dialect_levels: &[serde_json::Value],
    dialect: &str,
) -> serde_json::Value {
    for dl in dialect_levels {
        if let Some(dl_dialect) = dl.get("dialect").and_then(|v| v.as_str())
            && dl_dialect == dialect
            && let Some(level) = dl.get("level")
        {
            return level.clone();
        }
    }
    // Default: CEFR B1 for non-Japanese, JLPT N3 for Japanese
    if dialect.starts_with("japanese") {
        serde_json::json!({"Jlpt": "N3"})
    } else {
        serde_json::json!({"Cefr": "B1"})
    }
}

fn remove_settings_from_root(data: &mut serde_json::Value) {
    if let Some(obj) = data.as_object_mut() {
        obj.remove("formality");
        obj.remove("teaching_mode");
        obj.remove("language_options");
        obj.remove("dialect_levels");
    }
}

fn value_or(
    source: &serde_json::Value,
    key: &str,
    default: serde_json::Value,
) -> serde_json::Value {
    source.get(key).cloned().unwrap_or(default)
}

fn extract_settings_from_branches(data: &mut serde_json::Value) {
    let branches = match data.get("branches").and_then(|v| v.as_array()).cloned() {
        Some(b) if !b.is_empty() => b,
        _ => {
            // No branches - use defaults
            data["formality"] = serde_json::json!("informal");
            data["teaching_mode"] = serde_json::json!("immersive");
            data["language_options"] = serde_json::json!({});
            data["dialect_levels"] = serde_json::json!([]);
            return;
        }
    };

    // Extract settings from first branch
    if let Some(settings) = branches[0].get("settings") {
        data["formality"] = value_or(settings, "formality", serde_json::json!("informal"));
        data["teaching_mode"] = value_or(settings, "teaching_mode", serde_json::json!("immersive"));
        data["language_options"] = value_or(settings, "language_options", serde_json::json!({}));

        // Reconstruct dialect_levels from all branches
        data["dialect_levels"] = reconstruct_dialect_levels(&branches);
    }
}

fn reconstruct_dialect_levels(branches: &[serde_json::Value]) -> serde_json::Value {
    let levels: Vec<serde_json::Value> = branches
        .iter()
        .filter_map(|branch| {
            let dialect = branch.get("dialect")?;
            let level = branch.get("settings")?.get("language_level")?;
            Some(serde_json::json!({ "dialect": dialect, "level": level }))
        })
        .collect();
    serde_json::json!(levels)
}

fn remove_settings_from_branches(data: &mut serde_json::Value) {
    if let Some(branches) = data.get_mut("branches").and_then(|v| v.as_array_mut()) {
        for branch in branches {
            if let Some(obj) = branch.as_object_mut() {
                obj.remove("settings");
            }
        }
    }
}

// ============ V4 → V5 Migration Functions ============

/// V4→V5: No transformation needed - serde(default) handles missing pronunciation_text
fn v4_to_v5_forward(data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V4→V5 migration: forward (no-op, serde handles defaults)");
    data
}

/// V5→V4: Strip pronunciation_text from all AgentResponse objects
fn v4_to_v5_backward(mut data: serde_json::Value) -> serde_json::Value {
    tracing::debug!("V4→V5 migration: backward (strip pronunciation_text)");
    strip_pronunciation_text_from_conversation_history(&mut data);
    data
}

fn strip_pronunciation_text_from_conversation_history(data: &mut serde_json::Value) {
    let branches = data.get_mut("branches").and_then(|b| b.as_array_mut());
    if let Some(branches) = branches {
        for branch in branches {
            strip_pronunciation_text_from_branch(branch);
        }
    }
}

fn strip_pronunciation_text_from_branch(branch: &mut serde_json::Value) {
    let history = branch
        .get_mut("conversation_history")
        .and_then(|h| h.as_array_mut());
    if let Some(history) = history {
        for msg in history {
            strip_pronunciation_text_from_message(msg);
        }
    }
}

fn strip_pronunciation_text_from_message(msg: &mut serde_json::Value) {
    let agent_content = msg
        .get_mut("content")
        .and_then(|c| c.get_mut("AgentMessage"))
        .and_then(|am| am.get_mut("content"));
    if let Some(obj) = agent_content.and_then(|ac| ac.as_object_mut()) {
        obj.remove("pronunciation_text");
    }
}

// ============ Migration Runner ============

/// Run all migrations from given version to current, using the registry
pub fn run_user_state_migrations(
    mut version: UserStateVersion,
    mut data: serde_json::Value,
) -> serde_json::Value {
    while let Some(step) = USER_STATE_MIGRATIONS.iter().find(|m| m.from == version) {
        data = (step.forward)(data);
        version = step.to;
    }
    data
}

pub fn migrate_user_state_to_current(
    from_version: UserStateVersion,
    data: serde_json::Value,
) -> Result<UserState, serde_json::Error> {
    let migrated = run_user_state_migrations(from_version, data);
    serde_json::from_value(migrated)
}

pub fn migrate_user_to_current(from_version: UserVersion, data: serde_json::Value) -> User {
    match from_version {
        UserVersion::V1 => {
            let v1: UserV1Data = serde_json::from_value(data).expect("Valid V1 user data");
            User::new_with_admin(v1.id, v1.username, v1.email, false)
        }
        UserVersion::V2Admin => serde_json::from_value(data).expect("Valid V2 user data"),
    }
}

fn v5_to_v6_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v5_to_v6_backward(mut data: serde_json::Value) -> serde_json::Value {
    remove_activity_snapshots(&mut data);
    remove_goal_completed(&mut data);
    remove_message_activity_fields(&mut data);
    data
}

fn remove_activity_snapshots(data: &mut serde_json::Value) {
    if let Some(branches) = data.get_mut("branches").and_then(|v| v.as_array_mut()) {
        for branch in branches {
            if let Some(object) = branch.as_object_mut() {
                object.remove("activity_snapshots");
            }
        }
    }
}

fn remove_goal_completed(data: &mut serde_json::Value) {
    if let Some(goals) = data
        .get_mut("learning_goals")
        .and_then(|v| v.as_array_mut())
    {
        for goal in goals {
            if let Some(object) = goal.as_object_mut() {
                object.remove("completed");
            }
        }
    }
}

fn remove_message_activity_fields(data: &mut serde_json::Value) {
    if let Some(messages) = data
        .get_mut("conversation_history")
        .and_then(|v| v.as_array_mut())
    {
        for message in messages {
            if let Some(object) = message.as_object_mut() {
                object.remove("activity_snapshot_id");
            }
            if let Some(analysis) = message
                .pointer_mut("/content/AgentMessage/content/analysis")
                .and_then(|v| v.as_object_mut())
            {
                analysis.remove("goal_completion");
            }
        }
    }
}

const V7_LANGUAGES: [Language; 3] = [Language::Malay, Language::Turkish, Language::Swahili];

fn v6_to_v7_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v6_to_v7_backward(data: serde_json::Value) -> serde_json::Value {
    delete_language_data(data, &V7_LANGUAGES)
}

const V8_LANGUAGES: [Language; 1] = [Language::Persian];

fn v7_to_v8_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v7_to_v8_backward(data: serde_json::Value) -> serde_json::Value {
    let mut data = delete_language_data(data, &V8_LANGUAGES);
    strip_language_option_field(&mut data, "persian_script");
    data
}

fn v8_to_v9_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v8_to_v9_backward(mut data: serde_json::Value) -> serde_json::Value {
    if let Some(object) = data.as_object_mut() {
        object.remove("revision");
        object.remove("revised_by");
        object.remove("revised_seq");
        object.remove("save_sequences");
    }
    data
}

fn v9_to_v10_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v9_to_v10_backward(data: serde_json::Value) -> serde_json::Value {
    let mut data = delete_language_data(data, &[Language::Mandarin]);
    strip_language_option_field(&mut data, "mandarin_script");
    strip_language_option_field(&mut data, "chinese_characters");
    data
}

fn v10_to_v11_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v10_to_v11_backward(data: serde_json::Value) -> serde_json::Value {
    delete_language_data(data, &[Language::Zulu, Language::Xhosa])
}

fn v11_to_v12_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v11_to_v12_backward(data: serde_json::Value) -> serde_json::Value {
    delete_language_data(data, &[Language::Vietnamese])
}

fn v12_to_v13_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v12_to_v13_backward(data: serde_json::Value) -> serde_json::Value {
    let mut data = delete_language_data(data, &[Language::Thai]);
    strip_language_option_field(&mut data, "thai_script");
    data
}

fn v13_to_v14_forward(data: serde_json::Value) -> serde_json::Value {
    data
}

fn v13_to_v14_backward(data: serde_json::Value) -> serde_json::Value {
    delete_language_data(data, &[Language::Portuguese])
}

fn strip_language_option_field(data: &mut serde_json::Value, field: &str) {
    let branches = data.get_mut("branches").and_then(|v| v.as_array_mut());
    for branch in branches.into_iter().flatten() {
        let options = branch
            .pointer_mut("/settings/language_options")
            .and_then(|v| v.as_object_mut());
        if let Some(options) = options {
            options.remove(field);
        }
    }
}

fn delete_language_data(mut data: serde_json::Value, languages: &[Language]) -> serde_json::Value {
    let ids: Vec<&str> = languages
        .iter()
        .flat_map(|language| Dialect::all_dialects_for_language(*language))
        .map(|dialect| dialect.id())
        .collect();
    remove_entries_by_dialect(&mut data, &ids);
    repair_message_languages(&mut data, languages);
    remove_plan_step_items(&mut data, &ids);
    repair_active_branch(&mut data);
    repair_selected_language(&mut data, languages);
    data
}

fn has_dialect(value: &serde_json::Value, pointer: &str, ids: &[&str]) -> bool {
    value
        .pointer(pointer)
        .and_then(|dialect| dialect.as_str())
        .is_some_and(|dialect| ids.contains(&dialect))
}

fn remove_array_entries(data: &mut serde_json::Value, key: &str, pointer: &str, ids: &[&str]) {
    if let Some(items) = data.get_mut(key).and_then(|v| v.as_array_mut()) {
        items.retain(|item| !has_dialect(item, pointer, ids));
    }
}

fn remove_entries_by_dialect(data: &mut serde_json::Value, ids: &[&str]) {
    remove_array_entries(data, "branches", "/dialect", ids);
    remove_array_entries(data, "conversation_history", "/metadata/dialect", ids);
    remove_array_entries(data, "learning_items", "/dialect", ids);
    remove_array_entries(data, "learning_goals", "/dialect", ids);
    remove_array_entries(data, "language_plans", "/dialect", ids);
}

fn repair_message_languages(data: &mut serde_json::Value, languages: &[Language]) {
    let removed: Vec<serde_json::Value> = languages.iter().map(|l| serde_json::json!(l)).collect();
    let history = data
        .get_mut("conversation_history")
        .and_then(|v| v.as_array_mut());
    for message in history.into_iter().flatten() {
        repair_message_language(message, &removed);
    }
}

fn repair_message_language(message: &mut serde_json::Value, removed: &[serde_json::Value]) {
    let actual = message
        .pointer("/metadata/dialect")
        .and_then(|dialect| dialect.as_str())
        .and_then(Dialect::from_id)
        .map(|dialect| serde_json::json!(dialect.language()));
    if let (Some(actual), Some(slot)) = (actual, message.pointer_mut("/metadata/language"))
        && removed.contains(slot)
    {
        *slot = actual;
    }
}

fn remove_plan_step_items(data: &mut serde_json::Value, ids: &[&str]) {
    let plans = data
        .get_mut("language_plans")
        .and_then(|v| v.as_array_mut());
    for plan in plans.into_iter().flatten() {
        let steps = plan.get_mut("steps").and_then(|v| v.as_array_mut());
        for step in steps.into_iter().flatten() {
            remove_step_items(step, ids);
        }
    }
}

fn remove_step_items(step: &mut serde_json::Value, ids: &[&str]) {
    let items = step
        .pointer_mut("/step_type/Learning/content/items")
        .and_then(|v| v.as_array_mut());
    if let Some(items) = items {
        items.retain(|item| !has_dialect(item, "/dialect", ids));
    }
}

fn repair_active_branch(data: &mut serde_json::Value) {
    let active = data["active_branch_id"].clone();
    let ids: Vec<serde_json::Value> = data["branches"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|branch| branch["id"].clone())
        .collect();
    if ids.contains(&active) {
        return;
    }
    match ids.first() {
        Some(first) => data["active_branch_id"] = first.clone(),
        None => insert_fallback_branch(data),
    }
}

fn insert_fallback_branch(data: &mut serde_json::Value) {
    let dialect = UserState::default_dialect_for_language(Language::Spanish, false)
        .expect("Spanish language must have available dialects");
    let branch = ConversationBranch::new(
        None,
        None,
        None,
        dialect,
        vec![],
        None,
        BranchSettings::for_dialect(dialect),
    );
    data["active_branch_id"] = serde_json::json!(branch.id);
    data["branches"] = serde_json::json!([branch]);
}

fn repair_selected_language(data: &mut serde_json::Value, languages: &[Language]) {
    if !languages
        .iter()
        .any(|language| data["selected_language"] == serde_json::json!(language))
    {
        return;
    }
    if let Some(language) = active_branch_language(data) {
        data["selected_language"] = language;
    }
}

fn active_branch_language(data: &serde_json::Value) -> Option<serde_json::Value> {
    data["branches"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|branch| branch["id"] == data["active_branch_id"])
        .and_then(|branch| branch["dialect"].as_str())
        .and_then(Dialect::from_id)
        .map(|dialect| serde_json::json!(dialect.language()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_version_default() {
        assert_eq!(UserVersion::default(), UserVersion::V2Admin);
    }

    #[test]
    fn test_user_state_version_default() {
        assert_eq!(UserStateVersion::default(), UserStateVersion::V14Portuguese);
    }

    #[test]
    fn test_user_version_serialization() {
        let version = UserVersion::V1;
        let json = serde_json::to_string(&version).unwrap();
        let deserialized: UserVersion = serde_json::from_str(&json).unwrap();
        assert_eq!(version, deserialized);
    }

    #[test]
    fn test_user_state_version_serialization() {
        let version = UserStateVersion::V1;
        let json = serde_json::to_string(&version).unwrap();
        let deserialized: UserStateVersion = serde_json::from_str(&json).unwrap();
        assert_eq!(version, deserialized);
    }

    #[test]
    fn test_versioned_data_new_with_user_version() {
        let data = serde_json::json!({"id": "test-id", "name": "test"});
        let versioned = VersionedData::<UserVersion>::new(data.clone());

        assert_eq!(versioned.version, UserVersion::V2Admin);
        assert_eq!(versioned.data, data);
    }

    #[test]
    fn test_versioned_data_new_with_user_state_version() {
        let data = serde_json::json!({"user_id": "test-id", "learning_items": []});
        let versioned = VersionedData::<UserStateVersion>::new(data.clone());

        assert_eq!(versioned.version, UserStateVersion::V14Portuguese);
        assert_eq!(versioned.data, data);
    }

    #[test]
    fn test_versioned_data_with_version() {
        let data = serde_json::json!({"id": "test"});
        let versioned = VersionedData::with_version(UserVersion::V1, data.clone());

        assert_eq!(versioned.version, UserVersion::V1);
        assert_eq!(versioned.data, data);
    }

    #[test]
    fn test_versioned_data_serialization_user_version() {
        let data = serde_json::json!({"id": "test", "value": 42});
        let versioned = VersionedData::with_version(UserVersion::V1, data);
        let json = serde_json::to_string(&versioned).unwrap();

        assert!(json.contains("\"version\""));
        assert!(json.contains("\"V1\""));
        assert!(json.contains("\"data\""));
        assert!(json.contains("\"id\""));
        assert!(json.contains("\"value\""));
    }

    #[test]
    fn test_versioned_data_deserialization_user_version() {
        let original = VersionedData::with_version(
            UserVersion::V1,
            serde_json::json!({"id": "test", "value": 42}),
        );
        let json = serde_json::to_string(&original).unwrap();
        let deserialized: VersionedData<UserVersion> = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.version, original.version);
        assert_eq!(deserialized.data, original.data);
    }

    #[test]
    fn test_versioned_data_serialization_user_state_version() {
        let data = serde_json::json!({"user_id": "123", "items": []});
        let versioned = VersionedData::with_version(UserStateVersion::V1, data);
        let json = serde_json::to_string(&versioned).unwrap();

        assert!(json.contains("\"version\""));
        assert!(json.contains("\"V1\""));
        assert!(json.contains("\"data\""));
    }

    #[test]
    fn test_versioned_data_deserialization_user_state_version() {
        let original = VersionedData::with_version(
            UserStateVersion::V1,
            serde_json::json!({"user_id": "123"}),
        );
        let json = serde_json::to_string(&original).unwrap();
        let deserialized: VersionedData<UserStateVersion> = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.version, original.version);
        assert_eq!(deserialized.data, original.data);
    }

    #[test]
    fn test_versioned_data_clone() {
        let original =
            VersionedData::with_version(UserVersion::V1, serde_json::json!({"id": "test"}));
        let cloned = original.clone();

        assert_eq!(cloned.version, original.version);
        assert_eq!(cloned.data, original.data);
    }

    #[test]
    fn test_versioned_data_equality() {
        let data = serde_json::json!({"id": "test"});
        let v1 = VersionedData::with_version(UserVersion::V1, data.clone());
        let v2 = VersionedData::with_version(UserVersion::V1, data);

        assert_eq!(v1, v2);
    }

    #[test]
    fn test_versioned_data_inequality_different_versions() {
        let data1 = serde_json::json!({"id": "test1"});
        let data2 = serde_json::json!({"id": "test2"});

        let v1 = VersionedData::with_version(UserVersion::V1, data1);
        let v2 = VersionedData::with_version(UserVersion::V1, data2);

        assert_ne!(v1, v2);
    }

    #[test]
    fn test_versioned_data_complex_json() {
        let data = serde_json::json!({
            "id": "user-123",
            "name": "John Doe",
            "items": [
                {"id": 1, "name": "item1"},
                {"id": 2, "name": "item2"}
            ],
            "metadata": {
                "created": "2024-01-01",
                "updated": "2024-01-02"
            }
        });

        let versioned = VersionedData::with_version(UserStateVersion::V1, data.clone());
        let json = serde_json::to_string(&versioned).unwrap();
        let deserialized: VersionedData<UserStateVersion> = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized, versioned);
    }

    // ============ Registry-Based Migration Tests ============

    #[test]
    fn test_v1_to_v2_forward_wraps_items() {
        // JSON structure matches Message serialization: content.AgentMessage.content
        let v1_data = serde_json::json!({
            "conversation_history": [{
                "id": "msg-1",
                "parent_id": null,
                "metadata": {},
                "content": {
                    "AgentMessage": {
                        "content": {
                            "response": "test",
                            "mistakes": [{"id": "1", "specific_mistake": "err"}],
                            "explained": [{"id": "2", "new_phrase": "phrase"}]
                        }
                    }
                }
            }]
        });

        let v2_data = super::v1_to_v2_forward(v1_data);

        let history = v2_data["conversation_history"].as_array().unwrap();
        let agent_response = &history[0]["content"]["AgentMessage"]["content"];
        let mistakes = agent_response["mistakes"].as_array().unwrap();
        let explained = agent_response["explained"].as_array().unwrap();

        // Should be wrapped as [item, 0]
        assert!(mistakes[0].as_array().is_some());
        assert_eq!(mistakes[0][1], 0);
        assert!(explained[0].as_array().is_some());
        assert_eq!(explained[0][1], 0);
    }

    #[test]
    fn test_v1_to_v2_backward_unwraps_items() {
        let v2_data = serde_json::json!({
            "conversation_history": [{
                "id": "msg-1",
                "parent_id": null,
                "metadata": {},
                "content": {
                    "AgentMessage": {
                        "content": {
                            "response": "test",
                            "mistakes": [[{"id": "1", "specific_mistake": "err"}, 5]]
                        }
                    }
                }
            }]
        });

        let v1_data = super::v1_to_v2_backward(v2_data);

        let history = v1_data["conversation_history"].as_array().unwrap();
        let agent_response = &history[0]["content"]["AgentMessage"]["content"];
        let mistakes = agent_response["mistakes"].as_array().unwrap();

        // Should be unwrapped to just item
        assert!(mistakes[0].as_object().is_some());
        assert_eq!(mistakes[0]["id"], "1");
    }

    #[test]
    fn test_run_migrations_v1_to_current() {
        let v1_data = serde_json::json!({
            "user_id": "test",
            "conversation_history": [{
                "id": "msg-1",
                "content": {
                    "AgentMessage": {
                        "content": {
                            "mistakes": [{"id": "1"}]
                        }
                    }
                }
            }]
        });

        let result = super::run_user_state_migrations(super::UserStateVersion::V1, v1_data);

        let history = result["conversation_history"].as_array().unwrap();
        let agent_response = &history[0]["content"]["AgentMessage"]["content"];
        let mistakes = agent_response["mistakes"].as_array().unwrap();
        assert!(mistakes[0].as_array().is_some()); // Wrapped as tuple
    }

    #[test]
    fn test_run_migrations_current_version_no_change() {
        let v5_data = serde_json::json!({
            "user_id": "test",
            "conversation_history": [],
            "branches": [{
                "id": "00000000-0000-0000-0000-000000000001",
                "dialect": "spanish_mexican",
                "settings": {
                    "formality": "informal",
                    "teaching_mode": "immersive",
                    "language_level": {"Cefr": "B1"},
                    "language_options": {}
                }
            }]
        });

        let result = super::run_user_state_migrations(
            super::UserStateVersion::V5PronunciationText,
            v5_data.clone(),
        );

        assert_eq!(result, v5_data);
    }

    fn extract_field_names(value: &serde_json::Value) -> Vec<String> {
        if let Some(obj) = value.as_object() {
            let mut fields: Vec<String> = obj.keys().cloned().collect();
            fields.sort();
            fields
        } else {
            Vec::new()
        }
    }

    #[test]
    fn test_user_structure_snapshot() {
        let user = User::new(
            uuid::Uuid::new_v4(),
            "testuser".to_string(),
            "test@example.com".to_string(),
        );

        let json = serde_json::to_value(&user).unwrap();
        let actual_fields = extract_field_names(&json);
        let expected_fields = vec!["email", "id", "is_admin", "username"];

        assert!(
            actual_fields == expected_fields,
            "STRUCTURE CHANGE DETECTED in User!\n\nExpected fields: {:?}\nActual fields:   {:?}\n\nTO FIX THIS TEST:\n1. Add new version variant to UserVersion enum (e.g., V2)\n2. Create UserV2 type alias in shared/src/models/versioning.rs\n3. Create migration struct and implement Migration<UserV1, UserV2>:\n   impl Migration<UserV1, UserV2> for UserV1ToV2 {{\n       fn migrate_forward(from: UserV1) -> UserV2 {{ ... }}\n       fn migrate_backward(to: UserV2) -> UserV1 {{ ... }}\n   }}\n4. Update CURRENT_USER_VERSION constant to V2\n5. Update this test's expected fields to match new structure\n\nSee shared/src/models/versioning.rs for migration examples.",
            expected_fields,
            actual_fields
        );
    }

    // Note: formality, teaching_mode, language_options, dialect_levels
    // have been moved to BranchSettings (stored in branches[].settings)
    const USER_STATE_FIELDS: [&str; 17] = [
        "active_branch_id",
        "branches",
        "conversation_history",
        "is_admin",
        "language_plans",
        "learning_goals",
        "learning_items",
        "revised_by",
        "revised_seq",
        "revision",
        "save_sequences",
        "selected_language",
        "show_experimental_dialects",
        "tts_enabled",
        "usage_stats",
        "user_gender",
        "user_id",
    ];

    #[test]
    fn test_user_state_structure_snapshot() {
        let state = UserState::new(uuid::Uuid::new_v4());

        let json = serde_json::to_value(&state).unwrap();
        let actual_fields = extract_field_names(&json);

        let expected_fields = USER_STATE_FIELDS;
        assert!(
            actual_fields == expected_fields,
            "STRUCTURE CHANGE DETECTED in UserState!\n\nExpected fields: {:?}\nActual fields:   {:?}\n\nTO FIX THIS TEST:\n1. Add new version variant to UserStateVersion enum (e.g., V2)\n2. Create UserStateV2 type alias in shared/src/models/versioning.rs\n3. Create migration struct and implement Migration<UserStateV1, UserStateV2>:\n   impl Migration<UserStateV1, UserStateV2> for UserStateV1ToV2 {{\n       fn migrate_forward(from: UserStateV1) -> UserStateV2 {{ ... }}\n       fn migrate_backward(to: UserStateV2) -> UserStateV1 {{ ... }}\n   }}\n4. Update CURRENT_USER_STATE_VERSION constant to V2\n5. Update this test's expected fields to match new structure\n\nSee shared/src/models/versioning.rs for migration examples.",
            expected_fields,
            actual_fields
        );
    }

    #[test]
    fn test_migrate_user_v1_to_v2_admin() {
        let v1_data = serde_json::json!({
            "id": "550e8400-e29b-41d4-a716-446655440000",
            "username": "testuser",
            "email": "test@example.com"
        });
        let user = migrate_user_to_current(UserVersion::V1, v1_data);
        assert_eq!(user.username, "testuser");
        assert!(!user.is_admin);
    }

    #[test]
    fn test_migrate_user_v2_admin_passthrough() {
        let v2_data = serde_json::json!({
            "id": "550e8400-e29b-41d4-a716-446655440000",
            "username": "adminuser",
            "email": "admin@example.com",
            "is_admin": true
        });
        let user = migrate_user_to_current(UserVersion::V2Admin, v2_data);
        assert_eq!(user.username, "adminuser");
        assert!(user.is_admin);
    }

    // ============ Migration Guard Tests ============
    // These tests ensure migration integrity and prevent future bugs.
    // If you're reading this because a test failed, follow the instructions carefully.

    #[test]
    fn test_migrations_form_sequential_chain() {
        // GUARD: Migrations must form a sequential chain with no gaps.
        // Each migration's `to` must match the next migration's `from`.
        //
        // If this test fails, you have broken the migration chain.
        // Fix: Ensure your new migration connects properly to existing ones.

        let migrations = super::USER_STATE_MIGRATIONS;

        if migrations.is_empty() {
            // If no migrations, the only valid version is the current one
            return;
        }

        // Check that migrations chain together
        for i in 0..migrations.len() - 1 {
            assert_eq!(
                migrations[i].to,
                migrations[i + 1].from,
                "Migration chain broken between step {} and step {}. \
                Migration {} goes to {:?} but migration {} starts from {:?}",
                i,
                i + 1,
                i,
                migrations[i].to,
                i + 1,
                migrations[i + 1].from
            );
        }

        // The last migration must end at the current version
        let last = migrations.last().unwrap();
        assert_eq!(
            last.to, CURRENT_USER_STATE_VERSION,
            "Last migration does not end at CURRENT_USER_STATE_VERSION. \
            Last migration ends at {:?} but current version is {:?}",
            last.to, CURRENT_USER_STATE_VERSION
        );
    }

    #[test]
    fn test_migrations_start_from_oldest_version() {
        // GUARD: The first migration must start from V1 (the oldest version).
        //
        // If this test fails, you may have removed a migration or misordered them.

        let migrations = super::USER_STATE_MIGRATIONS;

        if migrations.is_empty() {
            panic!(
                "No migrations defined! If you changed UserState structure, \
                you MUST add a migration. See UserStateMigrationStep."
            );
        }

        assert_eq!(
            migrations[0].from,
            UserStateVersion::V1,
            "First migration must start from V1. Got {:?}",
            migrations[0].from
        );
    }

    fn real_agent_response() -> crate::models::agent::AgentResponse {
        use crate::models::agent::{AgentResponse, Explained, Mistake, MistakeCategory};

        // Create a REAL AgentResponse with learning items
        let mistake = Mistake::new(
            "hablar".to_string(),
            "habla".to_string(),
            MistakeCategory::SpellingError {
                context: "test".to_string(),
            },
        );
        let explained = Explained::new("órale".to_string(), "slang".to_string());

        // Create AgentResponse with V2 format (tuples)
        AgentResponse {
            response: "Test response".to_string(),
            mistakes: Some(vec![(mistake, 5)]),
            explained: Some(vec![(explained, 0)]),
            translated: None,
            exploratory: None,
            analysis: None,
            pronunciation_text: None,
        }
    }

    fn downgrade_items(content: &mut serde_json::Value, key: &str) {
        if let Some(items) = content.get_mut(key).and_then(|v| v.as_array_mut()) {
            let downgraded: Vec<serde_json::Value> = items
                .drain(..)
                .filter_map(|tuple| tuple.as_array().and_then(|arr| arr.first().cloned()))
                .collect();
            *items = downgraded;
        }
    }

    fn v1_message_json() -> serde_json::Value {
        use crate::models::{Dialect, Formality, Language, Message, MessageMetadata, TeachingMode};

        // Create a real Message
        let metadata = MessageMetadata::at_now(
            Formality::Informal,
            TeachingMode::Immersive,
            Language::Spanish,
            Dialect::SpanishMexican,
            uuid::Uuid::new_v4(),
        );
        let message = Message::agent_message(real_agent_response(), metadata, None);

        // Serialize the real message
        // Create V1 format by DOWNGRADING: unwrap tuples to just items
        let mut v1_msg_json = serde_json::to_value(&message).unwrap();
        if let Some(content) = v1_msg_json
            .get_mut("content")
            .and_then(|c| c.get_mut("AgentMessage"))
            .and_then(|am| am.get_mut("content"))
        {
            // Downgrade mistakes from [[item, score], ...] to [item, ...]
            downgrade_items(content, "mistakes");
            downgrade_items(content, "explained");
        }
        v1_msg_json
    }

    #[test]
    fn test_v1_to_v2_with_real_message_structure() {
        // GUARD: Test migration with REAL serialized structures, not hand-crafted JSON.
        // This ensures the migration handles actual Message/AgentResponse serialization.
        //
        // If this test fails after changing Message or AgentResponse:
        // 1. Check that the migration path matches the actual JSON structure
        // 2. The path is: msg["content"]["AgentMessage"]["content"]
        // 3. Update the migration if the serialization structure changed

        // Create V1 UserState with the downgraded message
        let v1_data = serde_json::json!({
            "user_id": uuid::Uuid::new_v4().to_string(),
            "conversation_history": [v1_message_json()],
            "learning_items": [],
            "branches": [],
            "active_branch_id": uuid::Uuid::nil().to_string(),
        });

        // Run migration V1 → V2
        let v2_data = super::run_user_state_migrations(UserStateVersion::V1, v1_data);

        // Verify: the migration should have wrapped items as tuples
        let history = v2_data["conversation_history"].as_array().unwrap();
        let agent_resp = &history[0]["content"]["AgentMessage"]["content"];
        let mistakes = agent_resp["mistakes"].as_array().unwrap();

        assert!(
            mistakes[0].as_array().is_some(),
            "Migration failed to wrap mistakes as tuples. \
            Expected [[item, score], ...] but got something else. \
            Check that migration path matches: msg[\"content\"][\"AgentMessage\"][\"content\"]"
        );
    }

    fn empty_agent_response() -> crate::models::agent::AgentResponse {
        crate::models::agent::AgentResponse {
            response: "test".to_string(),
            mistakes: None,
            explained: None,
            translated: None,
            exploratory: None,
            analysis: None,
            pronunciation_text: None,
        }
    }

    fn expected_agent_response_fields() -> Vec<&'static str> {
        vec![
            "analysis",
            "explained",
            "exploratory",
            "mistakes",
            "pronunciation_text",
            "response",
            "translated",
        ]
    }

    #[test]
    fn test_agent_response_structure_snapshot() {
        // GUARD: Detect changes to AgentResponse that require migration.
        //
        // If this test fails, you changed AgentResponse's serialized structure.
        // YOU MUST ADD A MIGRATION before updating the expected fields below.
        //
        // Steps to fix:
        // 1. Add a new UserStateVersion variant (e.g., V3NewField)
        // 2. Add a new migration entry to USER_STATE_MIGRATIONS
        // 3. Implement the forward/backward migration functions
        // 4. Update CURRENT_USER_STATE_VERSION
        // 5. Update the expected_fields below
        //
        // DO NOT just update expected_fields without adding a migration!
        // Existing user data will fail to load.

        let json = serde_json::to_value(empty_agent_response()).unwrap();
        let actual_fields = extract_field_names(&json);
        let expected_fields = expected_agent_response_fields();

        assert!(
            actual_fields == expected_fields,
            "STRUCTURE CHANGE DETECTED in AgentResponse!\n\n\
            Expected fields: {:?}\n\
            Actual fields:   {:?}\n\n\
            TO FIX THIS TEST:\n\
            1. Add new UserStateVersion variant (e.g., V3YourChange)\n\
            2. Add migration entry to USER_STATE_MIGRATIONS array\n\
            3. Implement forward/backward functions that transform the JSON\n\
            4. Update CURRENT_USER_STATE_VERSION constant\n\
            5. Update this test's expected_fields\n\n\
            IMPORTANT: The migration must handle:\n\
            - conversation_history[].content.AgentMessage.content\n\
            See existing v1_to_v2_forward for an example.",
            expected_fields,
            actual_fields
        );
    }

    #[test]
    fn test_migration_roundtrip_preserves_data() {
        // GUARD: Forward then backward migration should preserve data.
        //
        // If this test fails, your migration loses data during roundtrip.

        let original = serde_json::json!({
            "user_id": "test",
            "conversation_history": [{
                "id": "msg-1",
                "content": {
                    "AgentMessage": {
                        "content": {
                            "response": "hello",
                            "mistakes": [{"id": "m1", "specific_mistake": "err"}]
                        }
                    }
                }
            }]
        });

        // V1 → V2 → V1 should preserve data
        let v2 = super::v1_to_v2_forward(original.clone());
        let back_to_v1 = super::v1_to_v2_backward(v2);

        // Verify mistakes are back in original format
        let history = back_to_v1["conversation_history"].as_array().unwrap();
        let mistakes = &history[0]["content"]["AgentMessage"]["content"]["mistakes"];

        assert!(
            mistakes[0].as_object().is_some(),
            "Migration roundtrip failed: mistakes should be unwrapped to objects"
        );
        assert_eq!(mistakes[0]["id"], "m1");
    }

    #[test]
    fn test_v2_to_v3_forward_converts_cefr_levels() {
        let v2_data = serde_json::json!({
            "user_id": "test",
            "dialect_levels": [
                {"dialect": "spanish_mexican", "level": "B1"},
                {"dialect": "french_parisian", "level": "C1"}
            ]
        });

        let v3_data = super::v2_to_v3_forward(v2_data);

        let levels = v3_data["dialect_levels"].as_array().unwrap();
        assert_eq!(levels[0]["level"], serde_json::json!({"Cefr": "B1"}));
        assert_eq!(levels[1]["level"], serde_json::json!({"Cefr": "C1"}));
    }

    #[test]
    fn test_v2_to_v3_forward_converts_japanese_to_jlpt() {
        let v2_data = serde_json::json!({
            "user_id": "test",
            "dialect_levels": [
                {"dialect": "japanese_tokyo", "level": "B1"},
                {"dialect": "japanese_kansai", "level": "A1"}
            ]
        });

        let v3_data = super::v2_to_v3_forward(v2_data);

        let levels = v3_data["dialect_levels"].as_array().unwrap();
        assert_eq!(levels[0]["level"], serde_json::json!({"Jlpt": "N3"}));
        assert_eq!(levels[1]["level"], serde_json::json!({"Jlpt": "N5"}));
    }

    #[test]
    fn test_v2_to_v3_backward_converts_to_string() {
        let v3_data = serde_json::json!({
            "user_id": "test",
            "dialect_levels": [
                {"dialect": "spanish_mexican", "level": {"Cefr": "B2"}},
                {"dialect": "japanese_tokyo", "level": {"Jlpt": "N2"}}
            ]
        });

        let v2_data = super::v2_to_v3_backward(v3_data);

        let levels = v2_data["dialect_levels"].as_array().unwrap();
        assert_eq!(levels[0]["level"], "B2");
        assert_eq!(levels[1]["level"], "B2");
    }

    #[test]
    fn test_v3_migration_roundtrip() {
        let original = serde_json::json!({
            "user_id": "test",
            "dialect_levels": [
                {"dialect": "spanish_mexican", "level": "C1"},
                {"dialect": "arabic_egyptian", "level": "A2"}
            ]
        });

        let v3 = super::v2_to_v3_forward(original.clone());
        let back_to_v2 = super::v2_to_v3_backward(v3);

        let levels = back_to_v2["dialect_levels"].as_array().unwrap();
        assert_eq!(levels[0]["level"], "C1");
        assert_eq!(levels[1]["level"], "A2");
    }

    fn v1_fixture() -> serde_json::Value {
        serde_json::json!({
            "user_id": "test",
            "conversation_history": [{
                "id": "msg-1",
                "content": {"AgentMessage": {"content": {"mistakes": [{"id": "1"}]}}}
            }],
            "formality": "formal",
            "teaching_mode": "corrective",
            "language_options": {},
            "dialect_levels": [{"dialect": "spanish_mexican", "level": "B1"}],
            "branches": [{
                "id": "00000000-0000-0000-0000-000000000001",
                "dialect": "spanish_mexican"
            }]
        })
    }

    #[test]
    fn test_run_migrations_v1_to_v4() {
        let result = super::run_user_state_migrations(super::UserStateVersion::V1, v1_fixture());

        // V2 changes: mistakes wrapped as tuples
        let history = result["conversation_history"].as_array().unwrap();
        let mistakes = &history[0]["content"]["AgentMessage"]["content"]["mistakes"];
        assert!(mistakes[0].as_array().is_some());

        // V4 changes: settings moved to branch, removed from root
        assert_absent_from_root(&result, &["formality", "teaching_mode", "dialect_levels"]);

        let branches = result["branches"].as_array().unwrap();
        let settings = &branches[0]["settings"];
        assert_eq!(settings["formality"], "formal");
        assert_eq!(settings["teaching_mode"], "corrective");
        assert_eq!(
            settings["language_level"],
            serde_json::json!({"Cefr": "B1"})
        );
    }

    // ============ V3 → V4 Migration Tests ============

    const V3_ROOT_SETTINGS: [&str; 4] = [
        "formality",
        "teaching_mode",
        "dialect_levels",
        "language_options",
    ];

    fn assert_absent_from_root(data: &serde_json::Value, fields: &[&str]) {
        for field in fields {
            assert!(
                data.get(field).is_none(),
                "{field} should be removed from root"
            );
        }
    }

    #[test]
    fn test_v3_to_v4_forward_adds_settings_to_branches() {
        let v3_data = serde_json::json!({
            "user_id": "test",
            "formality": "formal",
            "teaching_mode": "explanatory",
            "language_options": {"japanese_script": "Hiragana"},
            "dialect_levels": [{"dialect": "spanish_mexican", "level": {"Cefr": "C1"}}],
            "branches": [{"id": "00000000-0000-0000-0000-000000000001", "dialect": "spanish_mexican"}]
        });

        let v4_data = super::v3_to_v4_forward(v3_data);

        // Settings should be added to branch
        let branches = v4_data["branches"].as_array().unwrap();
        let settings = &branches[0]["settings"];
        assert_eq!(settings["formality"], "formal");
        assert_eq!(settings["teaching_mode"], "explanatory");
        assert_eq!(
            settings["language_level"],
            serde_json::json!({"Cefr": "C1"})
        );
        assert_eq!(
            settings["language_options"],
            serde_json::json!({"japanese_script": "Hiragana"})
        );

        // Old fields should be removed from root
        assert_absent_from_root(&v4_data, &V3_ROOT_SETTINGS);
    }

    #[test]
    fn test_v3_to_v4_forward_uses_dialect_specific_levels() {
        let v3_data = serde_json::json!({
            "user_id": "test",
            "formality": "informal",
            "teaching_mode": "immersive",
            "language_options": {},
            "dialect_levels": [
                {"dialect": "spanish_mexican", "level": {"Cefr": "A1"}},
                {"dialect": "japanese_tokyo", "level": {"Jlpt": "N5"}}
            ],
            "branches": [
                {"id": "00000000-0000-0000-0000-000000000001", "dialect": "spanish_mexican"},
                {"id": "00000000-0000-0000-0000-000000000002", "dialect": "japanese_tokyo"}
            ]
        });

        let v4_data = super::v3_to_v4_forward(v3_data);

        let branches = v4_data["branches"].as_array().unwrap();
        assert_eq!(
            branches[0]["settings"]["language_level"],
            serde_json::json!({"Cefr": "A1"})
        );
        assert_eq!(
            branches[1]["settings"]["language_level"],
            serde_json::json!({"Jlpt": "N5"})
        );
    }

    #[test]
    fn test_v3_to_v4_forward_uses_default_level_for_unknown_dialect() {
        let v3_data = serde_json::json!({
            "user_id": "test",
            "formality": "informal",
            "teaching_mode": "immersive",
            "language_options": {},
            "dialect_levels": [],
            "branches": [
                {"id": "00000000-0000-0000-0000-000000000001", "dialect": "french_parisian"}
            ]
        });

        let v4_data = super::v3_to_v4_forward(v3_data);

        let branches = v4_data["branches"].as_array().unwrap();
        // Should use default CEFR B1 for non-Japanese
        assert_eq!(
            branches[0]["settings"]["language_level"],
            serde_json::json!({"Cefr": "B1"})
        );
    }

    fn v4_fixture_with_settings() -> serde_json::Value {
        serde_json::json!({
            "user_id": "test",
            "branches": [{
                "id": "00000000-0000-0000-0000-000000000001",
                "dialect": "spanish_mexican",
                "settings": {
                    "formality": "formal",
                    "teaching_mode": "corrective",
                    "language_level": {"Cefr": "C2"},
                    "language_options": {"arabic_script": "Naskh"}
                }
            }]
        })
    }

    #[test]
    fn test_v3_to_v4_backward_extracts_settings_from_branch() {
        let v3_data = super::v3_to_v4_backward(v4_fixture_with_settings());

        // Settings should be extracted to root
        assert_eq!(v3_data["formality"], "formal");
        assert_eq!(v3_data["teaching_mode"], "corrective");
        assert_eq!(
            v3_data["language_options"],
            serde_json::json!({"arabic_script": "Naskh"})
        );

        // dialect_levels should be reconstructed
        let levels = v3_data["dialect_levels"].as_array().unwrap();
        assert_eq!(levels.len(), 1);
        assert_eq!(levels[0]["dialect"], "spanish_mexican");
        assert_eq!(levels[0]["level"], serde_json::json!({"Cefr": "C2"}));

        // Settings should be removed from branches
        let branches = v3_data["branches"].as_array().unwrap();
        assert!(branches[0].get("settings").is_none());
    }

    #[test]
    fn test_v4_migration_roundtrip() {
        let original = serde_json::json!({
            "user_id": "test",
            "formality": "slang",
            "teaching_mode": "storyteller",
            "language_options": {},
            "dialect_levels": [
                {"dialect": "spanish_mexican", "level": {"Cefr": "B2"}}
            ],
            "branches": [
                {"id": "00000000-0000-0000-0000-000000000001", "dialect": "spanish_mexican"}
            ]
        });

        let v4 = super::v3_to_v4_forward(original.clone());
        let back_to_v3 = super::v3_to_v4_backward(v4);

        // Verify core settings are preserved
        assert_eq!(back_to_v3["formality"], "slang");
        assert_eq!(back_to_v3["teaching_mode"], "storyteller");

        // Verify dialect_levels are reconstructed
        let levels = back_to_v3["dialect_levels"].as_array().unwrap();
        assert_eq!(levels[0]["dialect"], "spanish_mexican");
        assert_eq!(levels[0]["level"], serde_json::json!({"Cefr": "B2"}));
    }

    // ============ V4 → V5 Migration Tests ============

    #[test]
    fn test_v4_to_v5_forward_preserves_data() {
        let v4_data = serde_json::json!({
            "branches": [{
                "conversation_history": [{
                    "content": {
                        "AgentMessage": {
                            "content": {
                                "response": "Hello"
                            }
                        }
                    }
                }]
            }]
        });
        let v5_data = super::v4_to_v5_forward(v4_data.clone());
        assert_eq!(v4_data, v5_data);
    }

    #[test]
    fn test_v4_to_v5_backward_strips_pronunciation_text() {
        let v5_data = serde_json::json!({
            "branches": [{
                "conversation_history": [{
                    "content": {
                        "AgentMessage": {
                            "content": {
                                "response": "Hello",
                                "pronunciation_text": "Hellooo"
                            }
                        }
                    }
                }]
            }]
        });
        let v4_data = super::v4_to_v5_backward(v5_data);
        let agent_content = &v4_data["branches"][0]["conversation_history"][0]["content"]["AgentMessage"]
            ["content"];
        assert!(agent_content.get("pronunciation_text").is_none());
        assert_eq!(agent_content["response"], "Hello");
    }
}

#[cfg(test)]
mod activity_migration_tests {
    use super::*;
    #[test]
    fn backward_migration_removes_activity_from_every_stored_owner() {
        let data = serde_json::json!({
            "branches": [{"activity_snapshots": [{"definition": {"partner_brief": "private"}}]}],
            "learning_goals": [{"goal": "Talk", "completed": true}],
            "conversation_history": [{"activity_snapshot_id": "id", "content": {"AgentMessage": {"content": {"analysis": {"goal_completion": [true], "mistake_scores": {}}}}}}]
        });
        let stripped = v5_to_v6_backward(data);
        assert!(stripped["branches"][0].get("activity_snapshots").is_none());
        assert!(stripped["learning_goals"][0].get("completed").is_none());
        assert!(
            stripped["conversation_history"][0]
                .get("activity_snapshot_id")
                .is_none()
        );
        let analysis = "/conversation_history/0/content/AgentMessage/content/analysis";
        assert!(
            stripped
                .pointer(&format!("{analysis}/goal_completion"))
                .is_none()
        );
        assert!(
            stripped
                .pointer(&format!("{analysis}/mistake_scores"))
                .is_some()
        );
    }
}

#[cfg(test)]
mod language_deletion_tests {
    use super::*;
    use crate::models::{
        Explained, Formality, LanguagePlan, LearningGoal, LearningItem, LearningItemType, Message,
        MessageMetadata, PlanContent, PlanStatus, PlanStep, StepStatus, StepType, TeachingMode,
    };
    use serde_json::json;
    use std::sync::Arc;
    use uuid::Uuid;

    const SPANISH: Dialect = Dialect::SpanishArgentinian;
    const TURKISH: Dialect = Dialect::TurkishIstanbul;
    const PERSIAN: Dialect = Dialect::PersianTehrani;

    fn branch(dialect: Dialect) -> ConversationBranch {
        let settings = BranchSettings::for_dialect(dialect);
        ConversationBranch::new(None, None, None, dialect, vec![], None, settings)
    }

    fn message(language: Language, dialect: Dialect) -> Message {
        let metadata = MessageMetadata::at_now(
            Formality::Informal,
            TeachingMode::Immersive,
            language,
            dialect,
            Uuid::new_v4(),
        );
        Message::user_message("hola".to_string(), metadata, None)
    }

    fn item(dialect: Dialect) -> LearningItem {
        let explained = Explained::new("phrase".to_string(), "meaning".to_string());
        LearningItem::new(LearningItemType::Explanation(explained), dialect)
    }

    fn goal(dialect: Dialect) -> LearningGoal {
        LearningGoal {
            completed: None,
            goal: "Talk".to_string(),
            dialect,
        }
    }

    fn plan(dialect: Dialect, item_dialects: &[Dialect]) -> LanguagePlan {
        let step = PlanStep {
            id: Uuid::new_v4(),
            step_number: 1,
            title: "Step".to_string(),
            step_type: StepType::Learning {
                content: PlanContent {
                    items: item_dialects.iter().map(|d| item(*d)).collect(),
                },
            },
            instructions: String::new(),
            status: StepStatus::NotStarted,
            started_at: None,
            completed_at: None,
        };
        let mut plan = LanguagePlan::new("Plan".to_string(), dialect, None, vec![step]);
        plan.status = PlanStatus::NotStarted;
        plan
    }

    fn state_with(
        branches: Vec<ConversationBranch>,
        active: usize,
        selected: Language,
    ) -> UserState {
        let mut state = UserState::new(Uuid::new_v4());
        state.active_branch_id = branches[active].id;
        state.branches = Arc::new(branches);
        state.selected_language = selected;
        state
    }

    fn fill_both_languages(state: &mut UserState, language: Language, dialect: Dialect) {
        state.conversation_history = Arc::new(vec![
            message(Language::Spanish, SPANISH),
            message(language, dialect),
        ]);
        state.learning_items = Arc::new(vec![item(SPANISH), item(dialect)]);
        state.learning_goals = Arc::new(vec![goal(SPANISH), goal(dialect)]);
        state.language_plans = Arc::new(vec![plan(SPANISH, &[]), plan(dialect, &[])]);
    }

    fn backward(state: &UserState) -> serde_json::Value {
        v6_to_v7_backward(serde_json::to_value(state).unwrap())
    }

    fn load_v6(data: serde_json::Value) -> UserState {
        migrate_user_state_to_current(UserStateVersion::V6BranchActivities, data).unwrap()
    }

    fn assert_without(state: &UserState, languages: &[Language]) {
        let removed = |d: &Dialect| languages.contains(&d.language());
        assert!(!languages.contains(&state.selected_language));
        assert!(!state.branches.iter().any(|b| removed(&b.dialect)));
        assert!(!state.learning_items.iter().any(|i| removed(&i.dialect)));
        assert!(!state.learning_goals.iter().any(|g| removed(&g.dialect)));
        assert!(!state.language_plans.iter().any(|p| removed(&p.dialect)));
        for m in state.conversation_history.iter() {
            assert!(!languages.contains(&m.metadata.language));
            assert!(!removed(&m.metadata.dialect));
        }
        for plan in state.language_plans.iter() {
            for step in &plan.steps {
                if let StepType::Learning { content } = &step.step_type {
                    assert!(!content.items.iter().any(|i| removed(&i.dialect)));
                }
            }
        }
    }

    #[test]
    fn test_v6_data_loads_at_v7_unchanged() {
        let state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        let data = serde_json::to_value(&state).unwrap();
        let migrated =
            run_user_state_migrations(UserStateVersion::V6BranchActivities, data.clone());
        assert_eq!(migrated, data);
        assert_eq!(load_v6(data), state);
    }

    #[test]
    fn test_v7_is_registered_with_backward_step() {
        let step = USER_STATE_MIGRATIONS
            .iter()
            .find(|m| m.from == UserStateVersion::V6BranchActivities)
            .unwrap();
        assert_eq!(step.to, UserStateVersion::V7TurkishMalaySwahili);
        let data = json!({"x": 1});
        assert_eq!((step.forward)(data.clone()), data);
        let state = state_with(vec![branch(SPANISH), branch(TURKISH)], 0, Language::Spanish);
        let stripped = (step.backward)(serde_json::to_value(&state).unwrap());
        assert_eq!(stripped["branches"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn test_active_branch_language_reads_active_branch_dialect() {
        let data = json!({"active_branch_id": "a", "branches": [{"id": "b", "dialect": "french_parisian"}, {"id": "a", "dialect": "spanish_mexican"}]});
        assert_eq!(active_branch_language(&data), Some(json!("spanish")));
        let missing = json!({"active_branch_id": "z", "branches": []});
        assert_eq!(active_branch_language(&missing), None);
    }

    #[test]
    fn test_case_17_backward_removes_turkish_and_activates_spanish() {
        let spanish = branch(SPANISH);
        let spanish_id = spanish.id;
        let mut state = state_with(vec![spanish, branch(TURKISH)], 1, Language::Turkish);
        fill_both_languages(&mut state, Language::Turkish, TURKISH);
        let loaded = load_v6(backward(&state));
        assert_without(&loaded, &V7_LANGUAGES);
        assert_eq!(loaded.active_branch_id, spanish_id);
        assert_eq!(loaded.selected_language, Language::Spanish);
        assert_eq!(loaded.branches.len(), 1);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(loaded.learning_items.len(), 1);
        assert_eq!(loaded.learning_goals.len(), 1);
        assert_eq!(loaded.language_plans.len(), 1);
    }

    #[test]
    fn test_case_18_only_turkish_data_becomes_fresh_account() {
        let mut state = state_with(vec![branch(TURKISH)], 0, Language::Turkish);
        state.conversation_history = Arc::new(vec![message(Language::Turkish, TURKISH)]);
        let loaded = load_v6(backward(&state));
        assert_without(&loaded, &V7_LANGUAGES);
        assert_eq!(loaded.branches.len(), 1);
        assert_eq!(loaded.branches[0].dialect, SPANISH);
        assert_eq!(loaded.active_branch_id, loaded.branches[0].id);
        assert_eq!(loaded.selected_language, Language::Spanish);
        assert!(loaded.conversation_history.is_empty());
    }

    #[test]
    fn test_case_19_plan_kept_with_turkish_step_item_removed() {
        let mut state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        state.language_plans = Arc::new(vec![plan(SPANISH, &[SPANISH, TURKISH])]);
        let loaded = load_v6(backward(&state));
        assert_without(&loaded, &V7_LANGUAGES);
        assert_eq!(loaded.language_plans.len(), 1);
        let StepType::Learning { content } = &loaded.language_plans[0].steps[0].step_type else {
            panic!("step must stay a learning step");
        };
        assert_eq!(content.items.len(), 1);
        assert_eq!(content.items[0].dialect, SPANISH);
    }

    #[test]
    fn test_case_21_kept_message_language_repaired() {
        let mut state = state_with(vec![branch(SPANISH)], 0, Language::Turkish);
        state.conversation_history = Arc::new(vec![message(Language::Turkish, SPANISH)]);
        let loaded = load_v6(backward(&state));
        assert_without(&loaded, &V7_LANGUAGES);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(
            loaded.conversation_history[0].metadata.language,
            Language::Spanish
        );
        assert_eq!(loaded.selected_language, Language::Spanish);
    }

    #[test]
    fn test_has_dialect_matches_ids_at_pointer() {
        let value =
            json!({"metadata": {"dialect": "turkish_istanbul"}, "dialect": "spanish_mexican"});
        assert!(has_dialect(
            &value,
            "/metadata/dialect",
            &["turkish_istanbul"]
        ));
        assert!(!has_dialect(&value, "/dialect", &["turkish_istanbul"]));
        assert!(!has_dialect(&value, "/missing", &["turkish_istanbul"]));
    }

    #[test]
    fn test_remove_array_entries_keeps_other_dialects() {
        let mut data = json!({"learning_items": [{"dialect": "turkish_cypriot"}, {"dialect": "spanish_mexican"}]});
        remove_array_entries(
            &mut data,
            "learning_items",
            "/dialect",
            &["turkish_cypriot"],
        );
        assert_eq!(
            data["learning_items"],
            json!([{"dialect": "spanish_mexican"}])
        );
    }

    #[test]
    fn test_remove_entries_by_dialect_covers_every_collection() {
        let entry =
            json!({"dialect": "swahili_nairobi", "metadata": {"dialect": "swahili_nairobi"}});
        let mut data = json!({
            "branches": [entry], "conversation_history": [entry], "learning_items": [entry],
            "learning_goals": [entry], "language_plans": [entry]
        });
        remove_entries_by_dialect(&mut data, &["swahili_nairobi"]);
        for key in [
            "branches",
            "conversation_history",
            "learning_items",
            "learning_goals",
            "language_plans",
        ] {
            assert_eq!(data[key], json!([]));
        }
    }

    #[test]
    fn test_repair_message_language_only_touches_removed_languages() {
        let removed = [json!("turkish")];
        let mut stale = json!({"metadata": {"language": "turkish", "dialect": "spanish_mexican"}});
        repair_message_language(&mut stale, &removed);
        assert_eq!(stale["metadata"]["language"], "spanish");
        let mut fine = json!({"metadata": {"language": "french", "dialect": "french_parisian"}});
        repair_message_language(&mut fine, &removed);
        assert_eq!(fine["metadata"]["language"], "french");
    }

    #[test]
    fn test_remove_step_items_ignores_review_steps() {
        let mut review = json!({"step_type": {"Review": {"review_step_ids": []}}});
        remove_step_items(&mut review, &["turkish_istanbul"]);
        assert_eq!(
            review,
            json!({"step_type": {"Review": {"review_step_ids": []}}})
        );
    }

    #[test]
    fn test_repair_active_branch_keeps_existing_active() {
        let mut data = json!({"active_branch_id": "b", "branches": [{"id": "a"}, {"id": "b"}]});
        repair_active_branch(&mut data);
        assert_eq!(data["active_branch_id"], "b");
    }

    #[test]
    fn test_repair_active_branch_falls_back_to_first_remaining() {
        let mut data = json!({"active_branch_id": "gone", "branches": [{"id": "a"}, {"id": "b"}]});
        repair_active_branch(&mut data);
        assert_eq!(data["active_branch_id"], "a");
    }

    #[test]
    fn test_insert_fallback_branch_builds_spanish_root() {
        let mut data = json!({"active_branch_id": "gone", "branches": []});
        insert_fallback_branch(&mut data);
        let branches = data["branches"].as_array().unwrap();
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0]["dialect"], SPANISH.id());
        assert_eq!(data["active_branch_id"], branches[0]["id"]);
    }

    fn backward_v8(state: &UserState) -> serde_json::Value {
        v7_to_v8_backward(serde_json::to_value(state).unwrap())
    }

    fn load_v7(data: serde_json::Value) -> UserState {
        migrate_user_state_to_current(UserStateVersion::V7TurkishMalaySwahili, data).unwrap()
    }

    fn branches_with_persian_script(data: &serde_json::Value) -> usize {
        data["branches"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| {
                b.pointer("/settings/language_options/persian_script")
                    .is_some()
            })
            .count()
    }

    #[test]
    fn test_v7_data_loads_at_v8_with_default_persian_script() {
        let state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        let mut data = serde_json::to_value(&state).unwrap();
        strip_language_option_field(&mut data, "persian_script");
        assert_eq!(branches_with_persian_script(&data), 0);
        assert_eq!(load_v7(data), state);
    }

    #[test]
    fn test_v8_is_registered_with_backward_step() {
        let step = USER_STATE_MIGRATIONS
            .iter()
            .find(|m| m.to == UserStateVersion::V8Persian)
            .unwrap();
        assert_eq!(step.from, UserStateVersion::V7TurkishMalaySwahili);
        let data = json!({"x": 1});
        assert_eq!((step.forward)(data.clone()), data);
        let state = state_with(vec![branch(SPANISH), branch(PERSIAN)], 0, Language::Spanish);
        let stripped = (step.backward)(serde_json::to_value(&state).unwrap());
        assert_eq!(stripped["branches"].as_array().unwrap().len(), 1);
        assert_eq!(branches_with_persian_script(&stripped), 0);
    }

    #[test]
    fn test_case_17_backward_removes_persian_and_strips_script() {
        let spanish = branch(SPANISH);
        let spanish_id = spanish.id;
        let mut state = state_with(vec![spanish, branch(PERSIAN)], 1, Language::Persian);
        fill_both_languages(&mut state, Language::Persian, PERSIAN);
        let data = backward_v8(&state);
        assert_eq!(branches_with_persian_script(&data), 0);
        let loaded = load_v7(data);
        assert_without(&loaded, &V8_LANGUAGES);
        assert_eq!(loaded.active_branch_id, spanish_id);
        assert_eq!(loaded.selected_language, Language::Spanish);
        assert_eq!(loaded.branches.len(), 1);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(loaded.learning_items.len(), 1);
        assert_eq!(loaded.learning_goals.len(), 1);
        assert_eq!(loaded.language_plans.len(), 1);
    }

    #[test]
    fn test_v8_backward_only_persian_data_becomes_fresh_account_without_script() {
        let mut state = state_with(vec![branch(Dialect::PersianTajik)], 0, Language::Persian);
        state.conversation_history =
            Arc::new(vec![message(Language::Persian, Dialect::PersianTajik)]);
        let data = backward_v8(&state);
        assert_eq!(branches_with_persian_script(&data), 0);
        let loaded = load_v7(data);
        assert_without(&loaded, &V8_LANGUAGES);
        assert_eq!(loaded.branches.len(), 1);
        assert_eq!(loaded.branches[0].dialect, SPANISH);
        assert_eq!(loaded.selected_language, Language::Spanish);
    }

    #[test]
    fn test_v8_backward_removes_persian_step_items_from_kept_plans() {
        let mut state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        state.language_plans = Arc::new(vec![plan(SPANISH, &[SPANISH, PERSIAN])]);
        let loaded = load_v7(backward_v8(&state));
        assert_without(&loaded, &V8_LANGUAGES);
        let StepType::Learning { content } = &loaded.language_plans[0].steps[0].step_type else {
            panic!("step must stay a learning step");
        };
        assert_eq!(content.items.len(), 1);
    }

    #[test]
    fn test_strip_language_option_field_removes_only_the_named_field() {
        let mut data = json!({"branches": [
            {"settings": {"language_options": {"arabic_script": "naskh", "persian_script": "naskh"}}},
            {"settings": {}},
            {}
        ]});
        strip_language_option_field(&mut data, "persian_script");
        assert_eq!(
            data["branches"][0]["settings"]["language_options"],
            json!({"arabic_script": "naskh"})
        );
        assert_eq!(data["branches"][1], json!({"settings": {}}));
    }

    #[test]
    fn test_repair_selected_language_leaves_kept_language() {
        let mut data = json!({"selected_language": "french", "active_branch_id": "a", "branches": [{"id": "a", "dialect": "spanish_mexican"}]});
        repair_selected_language(&mut data, &V7_LANGUAGES);
        assert_eq!(data["selected_language"], "french");
    }

    #[test]
    fn test_repair_selected_language_follows_active_branch() {
        let mut data = json!({"selected_language": "swahili", "active_branch_id": "a", "branches": [{"id": "a", "dialect": "french_parisian"}]});
        repair_selected_language(&mut data, &V7_LANGUAGES);
        assert_eq!(data["selected_language"], "french");
    }

    fn revised_state() -> UserState {
        let mut state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        state.revision = 4;
        state.revised_by = Some(uuid::Uuid::new_v4());
        state.revised_seq = 7;
        state.save_sequences.insert(state.revised_by.unwrap(), 7);
        state
    }

    #[test]
    fn test_v8_data_loads_at_v9_unrevised() {
        let state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        let mut data = serde_json::to_value(&state).unwrap();
        let object = data.as_object_mut().unwrap();
        object.remove("revision");
        object.remove("revised_by");
        object.remove("revised_seq");
        object.remove("save_sequences");
        let loaded = migrate_user_state_to_current(UserStateVersion::V8Persian, data).unwrap();
        assert_eq!(loaded, state);
        assert_eq!((loaded.revision, loaded.revised_by), (0, None));
        assert!(loaded.save_sequences.is_empty());
    }

    #[test]
    fn test_v9_is_registered_before_v10() {
        let last = &USER_STATE_MIGRATIONS[USER_STATE_MIGRATIONS.len() - 6];
        assert_eq!(last.from, UserStateVersion::V8Persian);
        assert_eq!(last.to, UserStateVersion::V9SaveRevision);
        let data = json!({"x": 1});
        assert_eq!((last.forward)(data.clone()), data);
    }

    #[test]
    fn mandarin_backward_removes_data_and_options() {
        let spanish = branch(SPANISH);
        let spanish_id = spanish.id;
        let mut state = state_with(
            vec![spanish, branch(Dialect::MandarinTaiwanese)],
            1,
            Language::Mandarin,
        );
        fill_both_languages(&mut state, Language::Mandarin, Dialect::MandarinTaiwanese);
        let data = v9_to_v10_backward(serde_json::to_value(&state).unwrap());
        let loaded: UserState = serde_json::from_value(data).unwrap();
        assert_without(&loaded, &[Language::Mandarin]);
        assert_eq!(loaded.active_branch_id, spanish_id);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(loaded.learning_items.len(), 1);
        assert_eq!(loaded.learning_goals.len(), 1);
        assert_eq!(loaded.language_plans.len(), 1);
    }

    #[test]
    fn v14_is_registered_last_and_current() {
        let last = USER_STATE_MIGRATIONS.last().unwrap();
        assert_eq!(
            (last.from, last.to),
            (UserStateVersion::V13Thai, UserStateVersion::V14Portuguese)
        );
        assert_eq!(last.to, CURRENT_USER_STATE_VERSION);
        let data = serde_json::json!({"x": 1});
        assert_eq!((last.forward)(data.clone()), data);
    }

    #[test]
    fn v13_is_registered_before_v14() {
        let last = &USER_STATE_MIGRATIONS[USER_STATE_MIGRATIONS.len() - 2];
        assert_eq!(
            (last.from, last.to),
            (UserStateVersion::V12Vietnamese, UserStateVersion::V13Thai)
        );
        let data = serde_json::json!({"x": 1});
        assert_eq!((last.forward)(data.clone()), data);
    }

    #[test]
    fn v14_forward_preserves_existing_state_and_save_guards() {
        let state = revised_state();
        let data = serde_json::to_value(&state).unwrap();
        assert_eq!(v13_to_v14_forward(data.clone()), data);
        assert_eq!(
            migrate_user_state_to_current(UserStateVersion::V13Thai, data).unwrap(),
            state
        );
    }

    #[test]
    fn v14_backward_removes_portuguese_and_keeps_existing_data() {
        let spanish = branch(SPANISH);
        let spanish_id = spanish.id;
        let mut state = state_with(
            vec![spanish, branch(Dialect::PortugueseBrazilian)],
            1,
            Language::Portuguese,
        );
        fill_both_languages(
            &mut state,
            Language::Portuguese,
            Dialect::PortugueseBrazilian,
        );
        let data = v13_to_v14_backward(serde_json::to_value(&state).unwrap());
        let loaded: UserState = serde_json::from_value(data).unwrap();
        assert_without(&loaded, &[Language::Portuguese]);
        assert_eq!(loaded.active_branch_id, spanish_id);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(loaded.learning_items.len(), 1);
        assert_eq!(loaded.learning_goals.len(), 1);
        assert_eq!(loaded.language_plans.len(), 1);
    }

    #[test]
    fn v13_forward_preserves_existing_state_and_save_guards() {
        let state = revised_state();
        let data = serde_json::to_value(&state).unwrap();
        assert_eq!(v12_to_v13_forward(data.clone()), data);
        assert_eq!(
            migrate_user_state_to_current(UserStateVersion::V12Vietnamese, data).unwrap(),
            state
        );
    }

    #[test]
    fn v12_account_loads_with_thai_script_default() {
        let state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        let mut data = serde_json::to_value(&state).unwrap();
        strip_language_option_field(&mut data, "thai_script");
        let loaded = migrate_user_state_to_current(UserStateVersion::V12Vietnamese, data).unwrap();
        let options = &loaded.branches[0].settings.language_options;
        assert_eq!(options.thai_script, crate::models::ThaiScript::Thai);
    }

    #[test]
    fn v13_backward_removes_thai_and_strips_thai_script() {
        let spanish = branch(SPANISH);
        let spanish_id = spanish.id;
        let mut state = state_with(
            vec![spanish, branch(Dialect::ThaiNorthern)],
            1,
            Language::Thai,
        );
        fill_both_languages(&mut state, Language::Thai, Dialect::ThaiNorthern);
        let data = v12_to_v13_backward(serde_json::to_value(&state).unwrap());
        for branch in data["branches"].as_array().unwrap() {
            let options = branch.pointer("/settings/language_options").unwrap();
            assert!(options.get("thai_script").is_none());
            assert!(options.get("arabic_script").is_some());
        }
        let loaded: UserState = serde_json::from_value(data).unwrap();
        assert_without(&loaded, &[Language::Thai]);
        assert_eq!(loaded.active_branch_id, spanish_id);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(loaded.learning_items.len(), 1);
        assert_eq!(loaded.learning_goals.len(), 1);
        assert_eq!(loaded.language_plans.len(), 1);
    }

    #[test]
    fn v12_is_registered_before_v13() {
        let last = &USER_STATE_MIGRATIONS[USER_STATE_MIGRATIONS.len() - 3];
        assert_eq!(
            (last.from, last.to),
            (
                UserStateVersion::V11ZuluXhosa,
                UserStateVersion::V12Vietnamese
            )
        );
        let data = serde_json::json!({"x": 1});
        assert_eq!((last.forward)(data.clone()), data);
    }

    #[test]
    fn v12_forward_preserves_existing_state_and_save_guards() {
        let state = revised_state();
        let data = serde_json::to_value(&state).unwrap();
        assert_eq!(v11_to_v12_forward(data.clone()), data);
        assert_eq!(
            migrate_user_state_to_current(UserStateVersion::V11ZuluXhosa, data).unwrap(),
            state
        );
    }

    #[test]
    fn v12_backward_removes_vietnamese_and_keeps_existing_data() {
        let spanish = branch(SPANISH);
        let spanish_id = spanish.id;
        let mut state = state_with(
            vec![spanish, branch(Dialect::VietnameseNorthern)],
            1,
            Language::Vietnamese,
        );
        fill_both_languages(
            &mut state,
            Language::Vietnamese,
            Dialect::VietnameseNorthern,
        );
        let data = v11_to_v12_backward(serde_json::to_value(&state).unwrap());
        let loaded: UserState = serde_json::from_value(data).unwrap();
        assert_without(&loaded, &[Language::Vietnamese]);
        assert_eq!(loaded.active_branch_id, spanish_id);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(loaded.learning_items.len(), 1);
        assert_eq!(loaded.learning_goals.len(), 1);
        assert_eq!(loaded.language_plans.len(), 1);
    }

    #[test]
    fn v11_is_registered_before_v12() {
        let last = &USER_STATE_MIGRATIONS[USER_STATE_MIGRATIONS.len() - 4];
        assert_eq!(
            (last.from, last.to),
            (
                UserStateVersion::V10Mandarin,
                UserStateVersion::V11ZuluXhosa
            )
        );
        let data = serde_json::json!({"x": 1});
        assert_eq!((last.forward)(data.clone()), data);
    }

    #[test]
    fn v11_forward_preserves_existing_state_and_save_guards() {
        let state = revised_state();
        let data = serde_json::to_value(&state).unwrap();
        assert_eq!(v10_to_v11_forward(data.clone()), data);
        assert_eq!(
            migrate_user_state_to_current(UserStateVersion::V10Mandarin, data).unwrap(),
            state
        );
    }

    fn zulu_xhosa_state() -> UserState {
        let mut state = state_with(
            vec![
                branch(SPANISH),
                branch(Dialect::ZuluStandard),
                branch(Dialect::XhosaStandard),
            ],
            2,
            Language::Xhosa,
        );
        fill_both_languages(&mut state, Language::Zulu, Dialect::ZuluStandard);
        Arc::make_mut(&mut state.conversation_history)
            .push(message(Language::Xhosa, Dialect::XhosaStandard));
        Arc::make_mut(&mut state.learning_items).push(item(Dialect::XhosaStandard));
        Arc::make_mut(&mut state.learning_goals).push(goal(Dialect::XhosaStandard));
        Arc::make_mut(&mut state.language_plans)
            .push(plan(Dialect::XhosaStandard, &[Dialect::XhosaStandard]));
        state
    }

    #[test]
    fn v11_backward_removes_both_languages_and_keeps_existing_data() {
        let state = zulu_xhosa_state();
        let spanish_branch = state.branches[0].clone();
        let data = v10_to_v11_backward(serde_json::to_value(&state).unwrap());
        let loaded: UserState = serde_json::from_value(data).unwrap();
        assert_without(&loaded, &[Language::Zulu, Language::Xhosa]);
        assert_eq!(loaded.branches.as_ref(), &vec![spanish_branch.clone()]);
        assert_eq!(loaded.active_branch_id, spanish_branch.id);
        assert_eq!(loaded.selected_language, Language::Spanish);
        assert_eq!(loaded.conversation_history.len(), 1);
        assert_eq!(loaded.learning_items.len(), 1);
        assert_eq!(loaded.learning_goals.len(), 1);
        assert_eq!(loaded.language_plans.len(), 1);
    }

    #[test]
    fn v10_backward_strips_both_fields_from_every_kept_branch() {
        let state = state_with(
            vec![branch(SPANISH), branch(Dialect::JapaneseTokyo)],
            0,
            Language::Spanish,
        );
        let backward = v9_to_v10_backward(serde_json::to_value(state).unwrap());
        for branch in backward["branches"].as_array().unwrap() {
            let options = branch.pointer("/settings/language_options").unwrap();
            assert!(options.get("mandarin_script").is_none());
            assert!(options.get("chinese_characters").is_none());
            assert!(options.get("arabic_script").is_some());
        }
    }

    #[test]
    fn v9_account_loads_with_mandarin_defaults() {
        let state = state_with(vec![branch(SPANISH)], 0, Language::Spanish);
        let mut data = serde_json::to_value(&state).unwrap();
        strip_language_option_field(&mut data, "mandarin_script");
        strip_language_option_field(&mut data, "chinese_characters");
        let loaded = migrate_user_state_to_current(UserStateVersion::V9SaveRevision, data).unwrap();
        let options = &loaded.branches[0].settings.language_options;
        assert_eq!(
            options.mandarin_script,
            crate::models::MandarinScript::HanziWithPinyin
        );
        assert_eq!(
            options.chinese_characters,
            crate::models::ChineseCharacters::Simplified
        );
    }

    #[test]
    fn test_v9_backward_strips_revision_and_ordering_fields() {
        let state = revised_state();
        let stripped = v8_to_v9_backward(serde_json::to_value(&state).unwrap());
        let fields = stripped.as_object().unwrap();
        assert!(
            !["revision", "revised_by", "revised_seq", "save_sequences"]
                .iter()
                .any(|f| fields.contains_key(*f))
        );
        let loaded = migrate_user_state_to_current(UserStateVersion::V8Persian, stripped).unwrap();
        assert_eq!(loaded.branches, state.branches);
        assert_eq!((loaded.revision, loaded.revised_seq), (0, 0));
        assert!(loaded.save_sequences.is_empty());
    }
}
