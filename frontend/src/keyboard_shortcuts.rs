use std::collections::HashMap;
use web_sys::KeyboardEvent;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ShortcutAction {
    ToggleDrawer,
    ToggleLearningPanel,
    TogglePracticeSettings,
    ToggleAutoSpeak,
    ReplayLastMessage,
    CycleDialect,
    CycleTeachingMode,
    CycleFormality,
    FocusGoalInput,
    FocusChatInput,
    OpenUsage,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyBinding {
    pub code: String,
    pub ctrl: bool,
    pub shift: bool,
}

impl KeyBinding {
    pub fn with_ctrl_shift(code: &str) -> Self {
        Self {
            code: code.to_string(),
            ctrl: true,
            shift: true,
        }
    }
}

pub fn default_shortcuts() -> HashMap<ShortcutAction, KeyBinding> {
    use ShortcutAction::*;
    [
        (ToggleDrawer, "BracketLeft"),
        (ToggleLearningPanel, "BracketRight"),
        (TogglePracticeSettings, "KeyP"),
        (ToggleAutoSpeak, "KeyA"),
        (ReplayLastMessage, "KeyR"),
        (CycleDialect, "KeyD"),
        (CycleTeachingMode, "KeyT"),
        (CycleFormality, "KeyF"),
        (FocusGoalInput, "KeyG"),
        (FocusChatInput, "KeyC"),
        (OpenUsage, "KeyU"),
    ]
    .into_iter()
    .map(|(action, code)| (action, KeyBinding::with_ctrl_shift(code)))
    .collect()
}

pub fn matches_binding(event: &KeyboardEvent, binding: &KeyBinding) -> bool {
    event.ctrl_key() == binding.ctrl
        && event.shift_key() == binding.shift
        && event.code() == binding.code
}

pub fn accesskey_documentation() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("ToggleDrawer", "Ctrl+Shift+[", "Toggle study drawer"),
        (
            "ToggleLearningPanel",
            "Ctrl+Shift+]",
            "Toggle learning panel",
        ),
        (
            "TogglePracticeSettings",
            "Ctrl+Shift+P",
            "Toggle practice settings",
        ),
        ("ToggleAutoSpeak", "Ctrl+Shift+A", "Toggle auto-speak/TTS"),
        ("ReplayLastMessage", "Ctrl+Shift+R", "Replay last message"),
        ("CycleDialect", "Ctrl+Shift+D", "Cycle dialect"),
        ("CycleTeachingMode", "Ctrl+Shift+T", "Cycle teaching mode"),
        ("CycleFormality", "Ctrl+Shift+F", "Cycle formality"),
        ("FocusGoalInput", "Ctrl+Shift+G", "Focus goal input"),
        ("FocusChatInput", "Ctrl+Shift+C", "Focus chat input"),
        ("OpenUsage", "Ctrl+Shift+U", "Open usage statistics"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shortcut_action_equality() {
        assert_eq!(ShortcutAction::ToggleDrawer, ShortcutAction::ToggleDrawer);
        assert_ne!(
            ShortcutAction::ToggleDrawer,
            ShortcutAction::ToggleLearningPanel
        );
    }

    #[test]
    fn test_key_binding_with_ctrl_shift() {
        let binding = KeyBinding::with_ctrl_shift("KeyA");
        assert_eq!(binding.code, "KeyA");
        assert!(binding.ctrl);
        assert!(binding.shift);
    }

    #[test]
    fn test_default_shortcuts_contains_all_actions() {
        let shortcuts = default_shortcuts();
        assert_eq!(shortcuts.len(), 11);
        assert!(shortcuts.contains_key(&ShortcutAction::ToggleDrawer));
        assert!(shortcuts.contains_key(&ShortcutAction::ToggleLearningPanel));
        assert!(shortcuts.contains_key(&ShortcutAction::TogglePracticeSettings));
        assert!(shortcuts.contains_key(&ShortcutAction::ToggleAutoSpeak));
        assert!(shortcuts.contains_key(&ShortcutAction::ReplayLastMessage));
        assert!(shortcuts.contains_key(&ShortcutAction::CycleDialect));
        assert!(shortcuts.contains_key(&ShortcutAction::CycleTeachingMode));
        assert!(shortcuts.contains_key(&ShortcutAction::CycleFormality));
        assert!(shortcuts.contains_key(&ShortcutAction::FocusGoalInput));
        assert!(shortcuts.contains_key(&ShortcutAction::FocusChatInput));
        assert!(shortcuts.contains_key(&ShortcutAction::OpenUsage));
    }

    #[test]
    fn test_open_usage_is_ctrl_shift_u() {
        let shortcuts = default_shortcuts();
        assert_eq!(
            shortcuts.get(&ShortcutAction::OpenUsage),
            Some(&KeyBinding::with_ctrl_shift("KeyU"))
        );
    }

    fn code_of(shortcuts: &HashMap<ShortcutAction, KeyBinding>, action: ShortcutAction) -> &str {
        &shortcuts.get(&action).unwrap().code
    }

    #[test]
    fn test_default_shortcuts_uses_correct_keys() {
        let shortcuts = default_shortcuts();
        assert_eq!(
            code_of(&shortcuts, ShortcutAction::ToggleDrawer),
            "BracketLeft"
        );
        assert_eq!(
            code_of(&shortcuts, ShortcutAction::ToggleLearningPanel),
            "BracketRight"
        );
        assert_eq!(
            code_of(&shortcuts, ShortcutAction::TogglePracticeSettings),
            "KeyP"
        );
        assert_eq!(code_of(&shortcuts, ShortcutAction::ToggleAutoSpeak), "KeyA");
    }

    #[test]
    fn test_accesskey_documentation_contains_all_implemented() {
        let docs = accesskey_documentation();
        assert_eq!(docs.len(), 11);

        let keys: Vec<&str> = docs.iter().map(|(_, key, _)| *key).collect();
        assert!(keys.contains(&"Ctrl+Shift+["));
        assert!(keys.contains(&"Ctrl+Shift+]"));
        assert!(keys.contains(&"Ctrl+Shift+P"));
        assert!(keys.contains(&"Ctrl+Shift+A"));
        assert!(keys.contains(&"Ctrl+Shift+R"));
        assert!(keys.contains(&"Ctrl+Shift+D"));
        assert!(keys.contains(&"Ctrl+Shift+T"));
        assert!(keys.contains(&"Ctrl+Shift+F"));
        assert!(keys.contains(&"Ctrl+Shift+G"));
        assert!(keys.contains(&"Ctrl+Shift+C"));
        assert!(keys.contains(&"Ctrl+Shift+U"));
    }

    #[test]
    fn test_accesskey_documentation_has_descriptions() {
        let docs = accesskey_documentation();
        for (name, key, description) in docs {
            assert!(!name.is_empty());
            assert!(!key.is_empty());
            assert!(!description.is_empty());
        }
    }
}
