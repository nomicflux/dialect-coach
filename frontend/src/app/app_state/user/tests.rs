use super::actions::{BranchAction, MessageAction, PlanAction, SettingsAction};
use super::*;
use dialect_coach_shared::models::MessageMetadata;
use dialect_coach_shared::models::{
    BranchSettings, ConversationBranch, Dialect, Formality, Language, TeachingMode,
};
use dialect_coach_shared::{CefrLevel, LanguageLevel, Message, UsageStats, UserState};
use std::sync::Arc;
use uuid::Uuid;

fn apply_user_state_action(state: &UserState, action: UserStateAction) -> Option<UserState> {
    use super::reducer::*;
    let mut next = state.clone();
    match action {
        UserStateAction::Message(a) => reduce_message(&mut next, a),
        UserStateAction::Learning(a) => reduce_learning(&mut next, a),
        UserStateAction::Branch(a) => reduce_branch(&mut next, a),
        UserStateAction::Plan(a) => reduce_plan(&mut next, a),
        UserStateAction::Settings(a) => reduce_settings(&mut next, a),
        UserStateAction::UpdateUsageStats(s) => next.usage_stats = s,
        UserStateAction::ReplaceUserState(s) => return Some(s),
        UserStateAction::ClearUserState => return None,
    }
    Some(next)
}

fn create_test_message(session_id: Uuid, parent_id: Option<Uuid>) -> Message {
    Message::user_message(
        "test".to_string(),
        MessageMetadata::at_now(
            Formality::Informal,
            TeachingMode::Immersive,
            Language::Spanish,
            Dialect::SpanishMexican,
            session_id,
        ),
        parent_id,
    )
}

fn undo_fixture() -> (UserState, Vec<Uuid>) {
    use super::reducer::{reduce_branch, reduce_message};
    let mut state = UserState::new(Uuid::new_v4());
    let mut ids = vec![];
    for text in ["A", "B", "C"] {
        let message = crate::test_fixtures::agent_message(text);
        ids.push(message.id);
        reduce_message(&mut state, MessageAction::Add(message));
    }
    reduce_branch(&mut state, BranchAction::Create(ids[1]));
    reduce_branch(&mut state, BranchAction::Create(ids[0]));
    state.active_branch_id = state.branches[1].id;
    (state, ids)
}

fn delete_for_undo(state: &mut UserState, id: Uuid) -> DeletedMessage {
    let deleted = capture_deleted_message(state, id).unwrap();
    super::reducer::reduce_message(state, MessageAction::Delete(id));
    deleted
}

#[test]
fn test_undo_restores_recorded_fork_memberships_after_switch() {
    let (mut state, ids) = undo_fixture();
    let before = state.clone();
    let deleted = delete_for_undo(&mut state, ids[1]);
    assert_eq!(deleted.branches.len(), 2);
    state.active_branch_id = state.branches[2].id;
    super::reducer::reduce_message(&mut state, MessageAction::UndoDelete(deleted));
    assert_eq!(state.branches, before.branches);
    assert_eq!(state.conversation_history, before.conversation_history);
    assert_eq!(state.active_branch_id, state.branches[2].id);
    state.active_branch_id = before.active_branch_id;
    assert_eq!(
        state.get_active_branch_messages(),
        before.get_active_branch_messages()
    );
}

#[test]
fn test_undo_root_does_not_add_it_to_an_unrelated_root_branch() {
    let (mut state, ids) = undo_fixture();
    super::reducer::reduce_branch(&mut state, BranchAction::CreateNew);
    let before = state.clone();
    let deleted = delete_for_undo(&mut state, ids[0]);
    super::reducer::reduce_message(&mut state, MessageAction::UndoDelete(deleted));
    assert_eq!(state, before);
}

#[test]
fn test_undo_preserves_later_messages_and_new_branch_membership() {
    let (mut state, ids) = undo_fixture();
    let deleted = delete_for_undo(&mut state, ids[1]);
    let later = crate::test_fixtures::agent_message("Later");
    super::reducer::reduce_message(&mut state, MessageAction::Add(later.clone()));
    super::reducer::reduce_branch(&mut state, BranchAction::Create(later.id));
    let new_branch = state.branches.last().unwrap().clone();
    super::reducer::reduce_message(&mut state, MessageAction::UndoDelete(deleted));
    let expected_ids = vec![ids[0], ids[1], later.id];
    assert_eq!(state.branches[1].message_ids, expected_ids);
    assert_eq!(state.branches[1].leaf_message_id, Some(later.id));
    assert_eq!(state.branches.last().unwrap(), &new_branch);
    assert_eq!(state.conversation_history.last().unwrap().id, later.id);
}

#[test]
fn test_successive_undo_restores_exact_history_and_branches() {
    let (mut state, ids) = undo_fixture();
    let before = state.clone();
    let first = delete_for_undo(&mut state, ids[1]);
    let second = delete_for_undo(&mut state, ids[0]);
    let third = delete_for_undo(&mut state, ids[2]);
    for deleted in [third, second, first] {
        super::reducer::reduce_message(&mut state, MessageAction::UndoDelete(deleted));
    }
    assert_eq!(state, before);
}

#[test]
fn test_capture_deleted_message_requires_an_existing_message() {
    let (state, _) = undo_fixture();
    assert!(capture_deleted_message(&state, Uuid::new_v4()).is_none());
}

#[test]
fn test_create_branch_reducer() {
    let mut state = UserState::new(Uuid::new_v4());

    // Create message A and add to conversation
    let session_id = Uuid::new_v4();
    let msg_a = create_test_message(session_id, None);
    Arc::make_mut(&mut state.conversation_history).push(msg_a.clone());

    let initial_branch_count = state.branches.len();

    let action = UserStateAction::Branch(BranchAction::Create(msg_a.id));
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(state.branches.len(), initial_branch_count + 1);
    let new_branch = state.branches.last().unwrap();
    assert_eq!(new_branch.parent_message_id, Some(msg_a.id));
    assert_eq!(new_branch.leaf_message_id, Some(msg_a.id));
    assert_eq!(state.active_branch_id, new_branch.id);
    // Phase 2: Verify message_ids is populated with path to fork point
    assert_eq!(new_branch.message_ids, vec![msg_a.id]);
}

#[test]
fn test_create_branch_copies_full_message_path() {
    let mut state = UserState::new(Uuid::new_v4());
    let session_id = Uuid::new_v4();

    // Create conversation chain: A -> B -> C
    let msg_a = create_test_message(session_id, None);
    let msg_b = create_test_message(session_id, Some(msg_a.id));
    let msg_c = create_test_message(session_id, Some(msg_b.id));

    Arc::make_mut(&mut state.conversation_history).push(msg_a.clone());
    Arc::make_mut(&mut state.conversation_history).push(msg_b.clone());
    Arc::make_mut(&mut state.conversation_history).push(msg_c.clone());

    // Update initial branch to point to C
    Arc::make_mut(&mut state.branches)[0].leaf_message_id = Some(msg_c.id);
    Arc::make_mut(&mut state.branches)[0].message_ids = vec![msg_a.id, msg_b.id, msg_c.id];

    // Branch from B
    let action = UserStateAction::Branch(BranchAction::Create(msg_b.id));
    state = apply_user_state_action(&state, action).unwrap();

    // New branch should have message_ids = [A, B]
    let new_branch = state.branches.last().unwrap();
    assert_eq!(new_branch.message_ids, vec![msg_a.id, msg_b.id]);
    assert_eq!(new_branch.parent_message_id, Some(msg_b.id));
    assert_eq!(new_branch.leaf_message_id, Some(msg_b.id));
}

#[test]
fn test_switch_branch_reducer() {
    let mut state = UserState::new(Uuid::new_v4());
    let new_branch_id = Uuid::new_v4();

    let action = UserStateAction::Branch(BranchAction::Switch(new_branch_id));
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(state.active_branch_id, new_branch_id);
}

#[test]
fn test_add_message_appends_to_message_ids() {
    let mut state = UserState::new(Uuid::new_v4());
    let session_id = Uuid::new_v4();

    // Initial branch should have empty message_ids
    assert_eq!(state.branches[0].message_ids, Vec::<Uuid>::new());

    // Add first message
    let msg_a = create_test_message(session_id, None);
    let action = UserStateAction::Message(MessageAction::Add(msg_a.clone()));
    state = apply_user_state_action(&state, action).unwrap();

    // Branch should now have [A]
    assert_eq!(state.branches[0].message_ids, vec![msg_a.id]);
    assert_eq!(state.branches[0].leaf_message_id, Some(msg_a.id));

    // Add second message
    let msg_b = create_test_message(session_id, Some(msg_a.id));
    let action = UserStateAction::Message(MessageAction::Add(msg_b.clone()));
    state = apply_user_state_action(&state, action).unwrap();

    // Branch should now have [A, B]
    assert_eq!(state.branches[0].message_ids, vec![msg_a.id, msg_b.id]);
    assert_eq!(state.branches[0].leaf_message_id, Some(msg_b.id));

    // Add third message
    let msg_c = create_test_message(session_id, Some(msg_b.id));
    let action = UserStateAction::Message(MessageAction::Add(msg_c.clone()));
    state = apply_user_state_action(&state, action).unwrap();

    // Branch should now have [A, B, C]
    assert_eq!(
        state.branches[0].message_ids,
        vec![msg_a.id, msg_b.id, msg_c.id]
    );
    assert_eq!(state.branches[0].leaf_message_id, Some(msg_c.id));
}

#[test]
fn test_delete_message_preserves_other_branches() {
    // This test verifies the fix for the original bug:
    // Branch 1: A→B, Branch 2: A→C
    // Delete C from Branch 2, switch to Branch 1, delete B
    // Both branches should still show A
    let mut state = UserState::new(Uuid::new_v4());
    let session_id = Uuid::new_v4();

    // Create message A in initial branch
    let msg_a = create_test_message(session_id, None);
    state = apply_user_state_action(
        &state,
        UserStateAction::Message(MessageAction::Add(msg_a.clone())),
    )
    .unwrap();

    // Create message B in initial branch (now A→B)
    let msg_b = create_test_message(session_id, Some(msg_a.id));
    state = apply_user_state_action(
        &state,
        UserStateAction::Message(MessageAction::Add(msg_b.clone())),
    )
    .unwrap();
    let branch1_id = state.active_branch_id;

    // Branch after A to create Branch 2
    state = apply_user_state_action(
        &state,
        UserStateAction::Branch(BranchAction::Create(msg_a.id)),
    )
    .unwrap();
    let branch2_id = state.active_branch_id;

    // Create message C in Branch 2 (now A→C)
    let msg_c = create_test_message(session_id, Some(msg_a.id));
    state = apply_user_state_action(
        &state,
        UserStateAction::Message(MessageAction::Add(msg_c.clone())),
    )
    .unwrap();

    // Delete C from Branch 2
    state = apply_user_state_action(
        &state,
        UserStateAction::Message(MessageAction::Delete(msg_c.id)),
    )
    .unwrap();

    // Branch 2 should have [A]
    let branch2 = state.branches.iter().find(|b| b.id == branch2_id).unwrap();
    assert_eq!(branch2.message_ids, vec![msg_a.id]);
    assert_eq!(branch2.leaf_message_id, Some(msg_a.id));

    // Switch to Branch 1 (A→B)
    state = apply_user_state_action(
        &state,
        UserStateAction::Branch(BranchAction::Switch(branch1_id)),
    )
    .unwrap();

    // Delete B from Branch 1
    state = apply_user_state_action(
        &state,
        UserStateAction::Message(MessageAction::Delete(msg_b.id)),
    )
    .unwrap();

    // Branch 1 should still have [A]
    let branch1 = state.branches.iter().find(|b| b.id == branch1_id).unwrap();
    assert_eq!(branch1.message_ids, vec![msg_a.id]);
    assert_eq!(branch1.leaf_message_id, Some(msg_a.id));

    // Branch 2 should still have [A]
    let branch2 = state.branches.iter().find(|b| b.id == branch2_id).unwrap();
    assert_eq!(branch2.message_ids, vec![msg_a.id]);
    assert_eq!(branch2.leaf_message_id, Some(msg_a.id));

    // Verify they are distinct branches
    assert_ne!(branch1_id, branch2_id);
}

#[test]
fn test_delete_branch_reducer() {
    let mut state = UserState::new(Uuid::new_v4());

    let msg = create_test_message(Uuid::new_v4(), None);
    Arc::make_mut(&mut state.conversation_history).push(msg.clone());

    Arc::make_mut(&mut state.branches).push(ConversationBranch::new(
        None,
        Some("ToDelete".to_string()),
        Some(msg.id),
        Dialect::SpanishMexican,
        vec![msg.id],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    ));
    let branch = state.branches.last().unwrap();
    let branch_id = branch.id;

    let initial_message_count = state.conversation_history.len();
    let action = UserStateAction::Branch(BranchAction::Delete(branch_id));
    state = apply_user_state_action(&state, action).unwrap();

    assert!(!state.branches.iter().any(|b| b.id == branch_id));
    assert_eq!(state.conversation_history.len(), initial_message_count);
}

#[test]
fn test_delete_active_branch_switches_to_first() {
    let mut state = UserState::new(Uuid::new_v4());
    let first_branch_id = state.branches.first().unwrap().id;

    let new_branch = ConversationBranch::new(
        None,
        Some("NewBranch".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let new_branch_id = new_branch.id;
    Arc::make_mut(&mut state.branches).push(new_branch);
    state.active_branch_id = new_branch_id;

    let action = UserStateAction::Branch(BranchAction::Delete(new_branch_id));
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(state.active_branch_id, first_branch_id);
}

#[test]
fn test_rename_branch_reducer() {
    let mut state = UserState::new(Uuid::new_v4());
    let branch_id = state.branches.first().unwrap().id;
    let new_name = "Renamed Branch".to_string();

    let action = UserStateAction::Branch(BranchAction::Rename(branch_id, new_name.clone()));
    state = apply_user_state_action(&state, action).unwrap();

    let branch = state.branches.iter().find(|b| b.id == branch_id).unwrap();
    assert_eq!(branch.name, Some(new_name));
}

#[test]
fn test_add_message_updates_leaf() {
    let mut state = UserState::new(Uuid::new_v4());
    let active_branch_id = state.active_branch_id;

    let msg1 = create_test_message(Uuid::new_v4(), None);
    let action1 = UserStateAction::Message(MessageAction::Add(msg1.clone()));
    state = apply_user_state_action(&state, action1).unwrap();

    let added_msg1 = state.conversation_history.last().unwrap();
    assert_eq!(added_msg1.parent_id, None);
    let msg1_id = added_msg1.id;

    let branch = state
        .branches
        .iter()
        .find(|b| b.id == active_branch_id)
        .unwrap();
    assert_eq!(branch.leaf_message_id, Some(msg1_id));

    let msg2 = create_test_message(Uuid::new_v4(), None);
    let action2 = UserStateAction::Message(MessageAction::Add(msg2));
    state = apply_user_state_action(&state, action2).unwrap();

    let added_msg2 = state.conversation_history.last().unwrap();
    assert_eq!(added_msg2.parent_id, Some(msg1_id));

    let branch = state
        .branches
        .iter()
        .find(|b| b.id == active_branch_id)
        .unwrap();
    assert_eq!(branch.leaf_message_id, Some(added_msg2.id));
}

#[test]
fn test_simple_branch_deletion() {
    let session_id = Uuid::new_v4();
    let mut state = UserState::new(session_id);

    // Create A→B
    let msg_a = create_test_message(session_id, None);
    Arc::make_mut(&mut state.conversation_history).push(msg_a.clone());
    let msg_b = create_test_message(session_id, Some(msg_a.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_b.clone());

    // Update initial branch to point to B
    Arc::make_mut(&mut state.branches)[0].leaf_message_id = Some(msg_b.id);

    // Create branch C→D from B
    let branch_cd = ConversationBranch::new(
        Some(msg_b.id),
        Some("C+D".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let branch_cd_id = branch_cd.id;
    Arc::make_mut(&mut state.branches).push(branch_cd);

    let msg_c = create_test_message(session_id, Some(msg_b.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_c.clone());
    let msg_d = create_test_message(session_id, Some(msg_c.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_d.clone());

    Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == branch_cd_id)
        .unwrap()
        .leaf_message_id = Some(msg_d.id);

    // Create branch X→Y from B (make active)
    let branch_xy = ConversationBranch::new(
        Some(msg_b.id),
        Some("X+Y".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let branch_xy_id = branch_xy.id;
    Arc::make_mut(&mut state.branches).push(branch_xy);
    state.active_branch_id = branch_xy_id;

    let msg_x = create_test_message(session_id, Some(msg_b.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_x.clone());
    let msg_y = create_test_message(session_id, Some(msg_x.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_y.clone());

    Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == branch_xy_id)
        .unwrap()
        .leaf_message_id = Some(msg_y.id);

    // Delete branch C+D
    let action = UserStateAction::Branch(BranchAction::Delete(branch_cd_id));
    state = apply_user_state_action(&state, action).unwrap();

    // Assert: All messages remain (A, B, C, D, X, Y); only branch metadata is deleted
    assert_eq!(state.conversation_history.len(), 6);
    assert!(state.conversation_history.iter().any(|m| m.id == msg_a.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_b.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_c.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_d.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_x.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_y.id));
    assert!(!state.branches.iter().any(|b| b.id == branch_cd_id));
}

#[test]
fn test_complex_nested_branch_deletion() {
    let session_id = Uuid::new_v4();
    let mut state = UserState::new(session_id);

    // Create A→B→X→W
    let msg_a = create_test_message(session_id, None);
    Arc::make_mut(&mut state.conversation_history).push(msg_a.clone());
    let msg_b = create_test_message(session_id, Some(msg_a.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_b.clone());
    let msg_x = create_test_message(session_id, Some(msg_b.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_x.clone());
    let msg_w = create_test_message(session_id, Some(msg_x.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_w.clone());

    Arc::make_mut(&mut state.branches)[0].leaf_message_id = Some(msg_w.id);

    // Create branch C→D from B
    let branch_cd = ConversationBranch::new(
        Some(msg_b.id),
        Some("C+D".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let branch_cd_id = branch_cd.id;
    Arc::make_mut(&mut state.branches).push(branch_cd);

    let msg_c = create_test_message(session_id, Some(msg_b.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_c.clone());
    let msg_d = create_test_message(session_id, Some(msg_c.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_d.clone());

    Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == branch_cd_id)
        .unwrap()
        .leaf_message_id = Some(msg_d.id);

    // Create branch Y from X
    let branch_y = ConversationBranch::new(
        Some(msg_x.id),
        Some("Y".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let branch_y_id = branch_y.id;
    Arc::make_mut(&mut state.branches).push(branch_y);

    let msg_y = create_test_message(session_id, Some(msg_x.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_y.clone());

    Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == branch_y_id)
        .unwrap()
        .leaf_message_id = Some(msg_y.id);

    // Delete branch Y
    let action = UserStateAction::Branch(BranchAction::Delete(branch_y_id));
    state = apply_user_state_action(&state, action).unwrap();

    // Assert: All messages remain (A, B, C, D, X, W, Y); only branch metadata deleted
    assert_eq!(state.conversation_history.len(), 7);
    assert!(state.conversation_history.iter().any(|m| m.id == msg_a.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_b.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_c.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_d.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_x.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_w.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_y.id));
    assert!(!state.branches.iter().any(|b| b.id == branch_y_id));

    // Delete branch C+D
    let action2 = UserStateAction::Branch(BranchAction::Delete(branch_cd_id));
    state = apply_user_state_action(&state, action2).unwrap();

    // Assert: All messages remain (A, B, C, D, X, W, Y); both branch metadata deleted
    assert_eq!(state.conversation_history.len(), 7);
    assert!(state.conversation_history.iter().any(|m| m.id == msg_a.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_b.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_c.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_d.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_x.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_w.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_y.id));
    assert!(!state.branches.iter().any(|b| b.id == branch_cd_id));
}

#[test]
fn test_delete_branch_with_sub_branches() {
    let session_id = Uuid::new_v4();
    let mut state = UserState::new(session_id);

    // Create A→B→C
    let msg_a = create_test_message(session_id, None);
    Arc::make_mut(&mut state.conversation_history).push(msg_a.clone());
    let msg_b = create_test_message(session_id, Some(msg_a.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_b.clone());
    let msg_c = create_test_message(session_id, Some(msg_b.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_c.clone());

    Arc::make_mut(&mut state.branches)[0].leaf_message_id = Some(msg_c.id);

    // Create branch D→E→F from C
    let branch_def = ConversationBranch::new(
        Some(msg_c.id),
        Some("D+E+F".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let branch_def_id = branch_def.id;
    Arc::make_mut(&mut state.branches).push(branch_def);

    let msg_d = create_test_message(session_id, Some(msg_c.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_d.clone());
    let msg_e = create_test_message(session_id, Some(msg_d.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_e.clone());
    let msg_f = create_test_message(session_id, Some(msg_e.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_f.clone());

    Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == branch_def_id)
        .unwrap()
        .leaf_message_id = Some(msg_f.id);

    // Delete branch D→E→F
    let action = UserStateAction::Branch(BranchAction::Delete(branch_def_id));
    state = apply_user_state_action(&state, action).unwrap();

    // Assert: All messages remain (A, B, C, D, E, F); only branch metadata deleted
    assert_eq!(state.conversation_history.len(), 6);
    assert!(state.conversation_history.iter().any(|m| m.id == msg_a.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_b.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_c.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_d.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_e.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_f.id));
    assert!(!state.branches.iter().any(|b| b.id == branch_def_id));
}

#[test]
fn test_delete_inactive_branch_preserves_active() {
    let session_id = Uuid::new_v4();
    let mut state = UserState::new(session_id);

    // Create A→B
    let msg_a = create_test_message(session_id, None);
    Arc::make_mut(&mut state.conversation_history).push(msg_a.clone());
    let msg_b = create_test_message(session_id, Some(msg_a.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_b.clone());

    Arc::make_mut(&mut state.branches)[0].leaf_message_id = Some(msg_b.id);

    // Create branch C→D from B (inactive)
    let branch_cd = ConversationBranch::new(
        Some(msg_b.id),
        Some("Inactive".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let branch_cd_id = branch_cd.id;
    Arc::make_mut(&mut state.branches).push(branch_cd);

    let msg_c = create_test_message(session_id, Some(msg_b.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_c.clone());
    let msg_d = create_test_message(session_id, Some(msg_c.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_d.clone());

    Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == branch_cd_id)
        .unwrap()
        .leaf_message_id = Some(msg_d.id);

    // Create branch X→Y from B (make active)
    let branch_xy = ConversationBranch::new(
        Some(msg_b.id),
        Some("Active".to_string()),
        None,
        Dialect::SpanishMexican,
        vec![],
        None,
        BranchSettings::for_dialect(Dialect::SpanishMexican),
    );
    let branch_xy_id = branch_xy.id;
    Arc::make_mut(&mut state.branches).push(branch_xy);
    state.active_branch_id = branch_xy_id;

    let msg_x = create_test_message(session_id, Some(msg_b.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_x.clone());
    let msg_y = create_test_message(session_id, Some(msg_x.id));
    Arc::make_mut(&mut state.conversation_history).push(msg_y.clone());

    Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == branch_xy_id)
        .unwrap()
        .leaf_message_id = Some(msg_y.id);

    // Get active branch messages before deletion
    let active_before: Vec<_> = state
        .get_active_branch_messages()
        .iter()
        .map(|m| m.id)
        .collect();

    // Delete the inactive C→D branch
    let action = UserStateAction::Branch(BranchAction::Delete(branch_cd_id));
    state = apply_user_state_action(&state, action).unwrap();

    // Get active branch messages after deletion
    let active_after: Vec<_> = state
        .get_active_branch_messages()
        .iter()
        .map(|m| m.id)
        .collect();

    // Assert: Active branch messages unchanged, all messages remain
    assert_eq!(active_before, active_after);
    assert_eq!(state.active_branch_id, branch_xy_id);
    assert!(state.conversation_history.iter().any(|m| m.id == msg_a.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_b.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_c.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_d.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_x.id));
    assert!(state.conversation_history.iter().any(|m| m.id == msg_y.id));
}

#[test]
fn test_update_usage_stats_preserves_conversation_branches() {
    let mut state = UserState::new(Uuid::new_v4());
    let msg = create_test_message(Uuid::new_v4(), None);
    state = apply_user_state_action(
        &state,
        UserStateAction::Message(MessageAction::Add(msg.clone())),
    )
    .unwrap();
    let history_len = state.conversation_history.len();
    let branch_ids: Vec<Uuid> = state.branches.iter().map(|b| b.id).collect();

    let updated = apply_user_state_action(
        &state,
        UserStateAction::UpdateUsageStats(UsageStats::default()),
    )
    .unwrap();

    assert_eq!(updated.conversation_history.len(), history_len);
    let updated_ids: Vec<Uuid> = updated.branches.iter().map(|b| b.id).collect();
    assert_eq!(updated_ids, branch_ids);
}

#[test]
fn test_add_score_accumulates() {
    assert_eq!(add_score(10, 8), 18);
    assert_eq!(add_score(50, 10), 60);
}

#[test]
fn test_add_score_caps_at_100() {
    assert_eq!(add_score(95, 10), 100);
    assert_eq!(add_score(100, 10), 100);
}

#[test]
fn test_add_score_handles_negative() {
    assert_eq!(add_score(20, -10), 10);
    assert_eq!(add_score(15, -10), 5);
}

#[test]
fn test_add_score_floors_at_zero() {
    assert_eq!(add_score(0, -5), 0);
    assert_eq!(add_score(3, -10), 0);
}

#[test]
fn test_cycle_formality() {
    assert_eq!(
        cycle_formality(Formality::Formal),
        Formality::ProfessionalCasual
    );
    assert_eq!(
        cycle_formality(Formality::ProfessionalCasual),
        Formality::Informal
    );
    assert_eq!(cycle_formality(Formality::Informal), Formality::Slang);
    assert_eq!(cycle_formality(Formality::Slang), Formality::Formal);
}

#[test]
fn test_cycle_teaching_mode() {
    assert_eq!(
        cycle_teaching_mode(TeachingMode::Immersive, true),
        TeachingMode::Corrective
    );
    assert_eq!(
        cycle_teaching_mode(TeachingMode::Corrective, true),
        TeachingMode::Explanatory
    );
    assert_eq!(
        cycle_teaching_mode(TeachingMode::Explanatory, true),
        TeachingMode::StoryTeller
    );
    assert_eq!(
        cycle_teaching_mode(TeachingMode::StoryTeller, true),
        TeachingMode::ErrorFinding
    );
    assert_eq!(
        cycle_teaching_mode(TeachingMode::ErrorFinding, true),
        TeachingMode::Debug
    );
    assert_eq!(
        cycle_teaching_mode(TeachingMode::Debug, true),
        TeachingMode::Immersive
    );
}

#[test]
fn test_cycle_dialect_action() {
    let mut state = UserState::new(Uuid::new_v4());
    state.selected_language = Language::Spanish;
    if let Some(branch) = Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == state.active_branch_id)
    {
        branch.dialect = Dialect::SpanishMexican;
    }
    state.show_experimental_dialects = true;

    let action = UserStateAction::Settings(SettingsAction::CycleDialect);
    state = apply_user_state_action(&state, action).unwrap();

    assert_ne!(state.active_branch_dialect(), Dialect::SpanishMexican);
}

#[test]
fn test_change_dialect_reuses_existing_branch() {
    let mut state = UserState::new(Uuid::new_v4());

    // Change to Spanish Argentinian - creates branch
    let action =
        UserStateAction::Settings(SettingsAction::ChangeDialect(Dialect::SpanishArgentinian));
    state = apply_user_state_action(&state, action).unwrap();
    let arg_branch_id = state.active_branch_id;

    // Change to Spanish Mexican - creates second branch
    let action = UserStateAction::Settings(SettingsAction::ChangeDialect(Dialect::SpanishMexican));
    state = apply_user_state_action(&state, action).unwrap();
    assert_ne!(state.active_branch_id, arg_branch_id);
    let branch_count = state.branches.len();

    // Change back to Spanish Argentinian - should REUSE first branch
    let action =
        UserStateAction::Settings(SettingsAction::ChangeDialect(Dialect::SpanishArgentinian));
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(state.active_branch_id, arg_branch_id); // Same branch
    assert_eq!(state.branches.len(), branch_count); // No new branch
}

#[test]
fn test_change_language_reuses_existing_branch() {
    let mut state = UserState::new(Uuid::new_v4());
    let spanish_branch_id = state.active_branch_id;

    // Change to Arabic - creates new branch (Arabic Levantine is non-experimental)
    let action = UserStateAction::Settings(SettingsAction::ChangeLanguage(Language::Arabic));
    state = apply_user_state_action(&state, action).unwrap();
    assert_ne!(state.active_branch_id, spanish_branch_id);
    let branch_count = state.branches.len();

    // Change back to Spanish - should REUSE original branch (same dialect)
    let action = UserStateAction::Settings(SettingsAction::ChangeLanguage(Language::Spanish));
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(state.active_branch_id, spanish_branch_id);
    assert_eq!(state.branches.len(), branch_count);
}

#[test]
fn test_cycle_formality_action() {
    use std::sync::Arc;
    let mut state = UserState::new(Uuid::new_v4());
    // Set branch formality to Formal
    if let Some(branch) = Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == state.active_branch_id)
    {
        branch.settings.formality = Formality::Formal;
    }

    let action = UserStateAction::Settings(SettingsAction::CycleFormality);
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(
        state.active_branch_settings().formality,
        Formality::ProfessionalCasual
    );
}

#[test]
fn test_cycle_teaching_mode_action() {
    use std::sync::Arc;
    let mut state = UserState::new(Uuid::new_v4());
    // Set branch teaching_mode to Immersive
    if let Some(branch) = Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == state.active_branch_id)
    {
        branch.settings.teaching_mode = TeachingMode::Immersive;
    }

    let action = UserStateAction::Settings(SettingsAction::CycleTeachingMode(true));
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(
        state.active_branch_settings().teaching_mode,
        TeachingMode::Corrective
    );
}
#[test]
fn test_language_plan_reducers() {
    use dialect_coach_shared::models::{
        LanguagePlan, PlanContent, PlanStatus, PlanStep, StepStatus, StepType,
    };

    let mut state = UserState::new(Uuid::new_v4());
    let branch_dialect = state.active_branch_dialect();
    let plan_id = Uuid::new_v4();
    let plan = LanguagePlan {
        id: plan_id,
        title: "Test Plan".to_string(),
        dialect: branch_dialect,
        description: None,
        steps: vec![
            PlanStep::new(
                1,
                "Welcome!".to_string(),
                StepType::Learning {
                    content: PlanContent::default(),
                },
                "Msg".to_string(),
            ),
            PlanStep::new(
                2,
                "Step 2".to_string(),
                StepType::Learning {
                    content: PlanContent::default(),
                },
                "Msg".to_string(),
            ),
        ],
        current_step_index: 0,
        status: PlanStatus::NotStarted,
        created_at: 0,
    };

    // Test AddLanguagePlan
    state = apply_user_state_action(&state, UserStateAction::Plan(PlanAction::Add(plan.clone())))
        .unwrap();
    assert_eq!(state.language_plans.len(), 1);
    assert_eq!(state.language_plans[0].id, plan_id);

    // Test SetActivePlan
    state = apply_user_state_action(
        &state,
        UserStateAction::Plan(PlanAction::SetActive(Some(plan_id))),
    )
    .unwrap();
    assert_eq!(state.active_branch_plan_id(), Some(plan_id));
    // Should auto-start
    assert_eq!(state.language_plans[0].status, PlanStatus::InProgress);
    assert_eq!(
        state.language_plans[0].current_step().unwrap().status,
        StepStatus::InProgress
    );

    // Test AdvancePlanStep
    state = apply_user_state_action(
        &state,
        UserStateAction::Plan(PlanAction::AdvanceStep(plan_id)),
    )
    .unwrap();
    assert_eq!(state.language_plans[0].current_step_index, 1);
    assert_eq!(
        state.language_plans[0].steps[0].status,
        StepStatus::Completed
    );
    assert_eq!(
        state.language_plans[0].steps[1].status,
        StepStatus::InProgress
    );

    // Test DeleteLanguagePlan
    state = apply_user_state_action(&state, UserStateAction::Plan(PlanAction::Delete(plan_id)))
        .unwrap();
    assert!(state.language_plans.is_empty());
    assert_eq!(state.active_branch_plan_id(), None);
}

#[test]
fn test_update_language_level_action() {
    let mut state = UserState::new(Uuid::new_v4());
    if let Some(branch) = Arc::make_mut(&mut state.branches)
        .iter_mut()
        .find(|b| b.id == state.active_branch_id)
    {
        branch.dialect = Dialect::SpanishMexican;
    }

    let action = UserStateAction::Settings(SettingsAction::UpdateLevel(LanguageLevel::Cefr(
        CefrLevel::C1,
    )));
    let updated = apply_user_state_action(&state, action).unwrap();

    // Level is now stored in branch settings
    assert_eq!(
        updated.active_branch_settings().language_level,
        LanguageLevel::Cefr(CefrLevel::C1)
    );
}

fn activity_definition() -> dialect_coach_shared::ActivityDefinition {
    dialect_coach_shared::ActivityDefinition {
        activity_id: Uuid::new_v4(),
        title: "Arrange a visit".into(),
        shared_context: "You are arranging a visit".into(),
        learner_brief: "Agree on a time".into(),
        partner_brief: "Only after five".into(),
        goals: vec![dialect_coach_shared::LearningGoal {
            goal: "Agree on a time".into(),
            dialect: Dialect::SpanishArgentinian,
            completed: None,
        }],
    }
}

#[test]
fn activity_fork_inherits_message_snapshot_not_later_edits_or_completion() {
    use super::reducer::{reduce_branch, reduce_learning, reduce_message};
    let mut state = UserState::new(Uuid::new_v4());
    let source = state.active_branch_id;
    let before = state.create_user_msg(Uuid::new_v4(), "Hola");
    reduce_message(&mut state, MessageAction::Add(before.clone()));
    let definition = activity_definition();
    let activity_id = definition.activity_id;
    reduce_branch(
        &mut state,
        BranchAction::ActivityGenerated {
            branch_id: source,
            expected_head: Some(before.id),
            definition,
        },
    );
    let input = state.create_user_msg(Uuid::new_v4(), "A las seis");
    reduce_message(&mut state, MessageAction::Add(input.clone()));
    let initial = state.current_activity(source).unwrap().clone();
    let origin = ReplyOrigin {
        branch_id: source,
        dialect: state.current_dialect(),
        plan_id: None,
        activity: Some(Box::new(dialect_coach_shared::ActivityContext {
            branch_id: source,
            snapshot: initial.clone(),
            activity_message_ids: vec![input.id],
        })),
        checked_head: Some(input.id),
    };
    let mut response = dialect_coach_shared::AgentResponse::from("De acuerdo");
    let mut analysis = dialect_coach_shared::AgentAnalysis::new();
    analysis.goal_completion = Some(vec![true]);
    response.analysis = Some(analysis);
    let reply = Message::agent_message(response, input.metadata.clone(), Some(input.id));
    reduce_message(
        &mut state,
        MessageAction::Reply {
            message: reply.clone(),
            origin,
        },
    );
    let achieved = state.current_activity(source).unwrap().clone();
    reduce_learning(
        &mut state,
        LearningAction::UpdateGoal(
            GoalTarget::Activity {
                branch_id: source,
                activity_id,
            },
            0,
            "  Bring a friend\n too  ".into(),
        ),
    );
    assert_eq!(
        state.current_activity(source).unwrap().definition.goals[0].completed,
        None
    );
    reduce_branch(
        &mut state,
        BranchAction::EndActivity {
            branch_id: source,
            activity_id,
        },
    );
    let after = state.create_user_msg(Uuid::new_v4(), "Gracias");
    reduce_message(&mut state, MessageAction::Add(after.clone()));
    reduce_branch(&mut state, BranchAction::Create(input.id));
    assert_eq!(
        state.current_activity(state.active_branch_id),
        Some(&initial)
    );
    assert!(
        !state
            .get_active_branch_messages()
            .iter()
            .any(|m| m.id == reply.id)
    );
    reduce_branch(&mut state, BranchAction::Switch(source));
    reduce_branch(&mut state, BranchAction::Create(reply.id));
    assert_eq!(
        state.current_activity(state.active_branch_id),
        Some(&achieved)
    );
    reduce_branch(&mut state, BranchAction::Switch(source));
    reduce_branch(&mut state, BranchAction::Create(before.id));
    assert!(state.current_activity(state.active_branch_id).is_none());
    reduce_branch(&mut state, BranchAction::Switch(source));
    reduce_branch(&mut state, BranchAction::Create(after.id));
    assert!(
        !state
            .current_activity(state.active_branch_id)
            .unwrap()
            .is_active()
    );
    let reloaded: UserState =
        serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    assert_eq!(reloaded.branches, state.branches);
}

#[test]
fn activity_edits_and_end_discard_late_completion_but_keep_origin_reply() {
    use super::reducer::{reduce_branch, reduce_learning, reduce_message};
    let mut state = UserState::new(Uuid::new_v4());
    let source = state.active_branch_id;
    let definition = activity_definition();
    let activity_id = definition.activity_id;
    reduce_branch(
        &mut state,
        BranchAction::ActivityGenerated {
            branch_id: source,
            expected_head: None,
            definition,
        },
    );
    let input = state.create_user_msg(Uuid::new_v4(), "A las seis");
    reduce_message(&mut state, MessageAction::Add(input.clone()));
    let origin = ReplyOrigin {
        branch_id: source,
        dialect: Dialect::SpanishMexican,
        plan_id: None,
        activity: Some(Box::new(dialect_coach_shared::ActivityContext {
            branch_id: source,
            snapshot: state.current_activity(source).unwrap().clone(),
            activity_message_ids: vec![input.id],
        })),
        checked_head: Some(input.id),
    };
    reduce_learning(
        &mut state,
        LearningAction::UpdateGoal(
            GoalTarget::Activity {
                branch_id: source,
                activity_id,
            },
            0,
            "New exact goal".into(),
        ),
    );
    let edited = state.current_activity(source).unwrap().snapshot_id;
    let mut analysis = dialect_coach_shared::AgentAnalysis::new();
    analysis.goal_completion = Some(vec![true]);
    reduce_branch(
        &mut state,
        BranchAction::ActivityChecked {
            origin: origin.clone(),
            analysis: analysis.clone(),
        },
    );
    assert_eq!(state.current_activity(source).unwrap().snapshot_id, edited);
    reduce_branch(
        &mut state,
        BranchAction::EndActivity {
            branch_id: source,
            activity_id,
        },
    );
    let closed = state.current_activity(source).unwrap().clone();
    reduce_branch(&mut state, BranchAction::CreateNew);
    let other = state.active_branch_id;
    let mut response = dialect_coach_shared::AgentResponse::from("Sí");
    response.analysis = Some(analysis);
    response.explained = Some(vec![(
        dialect_coach_shared::Explained::new("seis".into(), "six".into()),
        3,
    )]);
    let reply = Message::agent_message(response, input.metadata, Some(input.id));
    reduce_message(
        &mut state,
        MessageAction::Reply {
            message: reply.clone(),
            origin: origin.clone(),
        },
    );
    assert_eq!(state.active_branch_id, other);
    assert_eq!(state.current_activity(source), Some(&closed));
    assert!(state.get_active_branch_messages().is_empty());
    assert!(
        state
            .branches
            .iter()
            .find(|b| b.id == source)
            .unwrap()
            .message_ids
            .contains(&reply.id)
    );
    assert_eq!(
        state.learning_items.last().unwrap().dialect,
        Dialect::SpanishMexican
    );
    assert!(state.learning_goals.is_empty());
    reduce_branch(&mut state, BranchAction::Delete(source));
    let count = state.conversation_history.len();
    reduce_message(
        &mut state,
        MessageAction::Reply {
            message: reply,
            origin,
        },
    );
    assert_eq!(state.conversation_history.len(), count);
}

fn spanish_branch() -> ConversationBranch {
    let dialect = Dialect::SpanishMexican;
    let settings = BranchSettings::for_dialect(dialect);
    ConversationBranch::new(None, None, None, dialect, vec![], None, settings)
}

fn persian_script_of(state: &UserState, id: Uuid) -> dialect_coach_shared::models::PersianScript {
    let branch = state.branches.iter().find(|b| b.id == id).unwrap();
    branch.settings.language_options.persian_script
}

#[test]
fn test_set_persian_script_updates_active_branch_only() {
    use dialect_coach_shared::models::PersianScript;
    let mut state = UserState::new(Uuid::new_v4());
    let other = spanish_branch();
    let other_id = other.id;
    Arc::make_mut(&mut state.branches).push(other);

    let script = PersianScript::Nastaliq;
    let action = UserStateAction::Settings(SettingsAction::SetPersianScript(script));
    state = apply_user_state_action(&state, action).unwrap();

    assert_eq!(persian_script_of(&state, state.active_branch_id), script);
    assert_eq!(persian_script_of(&state, other_id), PersianScript::Naskh);
}

fn settings_after(state: &UserState, action: SettingsAction) -> UserState {
    apply_user_state_action(state, UserStateAction::Settings(action)).unwrap()
}

#[test]
fn test_change_formality_and_teaching_mode_update_the_active_branch() {
    let state = UserState::new(Uuid::new_v4());
    let state = settings_after(&state, SettingsAction::ChangeFormality(Formality::Slang));
    let mode = SettingsAction::ChangeTeachingMode(TeachingMode::Debug);
    let state = settings_after(&state, mode);
    assert_eq!(state.active_branch_settings().formality, Formality::Slang);
    assert_eq!(
        state.active_branch_settings().teaching_mode,
        TeachingMode::Debug
    );
}

#[test]
fn test_update_gender_and_toggles_change_the_user_state() {
    use dialect_coach_shared::models::UserGender;
    let before = UserState::new(Uuid::new_v4());
    let gender = SettingsAction::UpdateGender(UserGender::Female);
    let after = settings_after(&before, gender);
    assert_eq!(after.user_gender, UserGender::Female);
    let after = settings_after(&before, SettingsAction::ToggleTTS);
    assert_eq!(after.tts_enabled, !before.tts_enabled);
    let after = settings_after(&before, SettingsAction::ToggleExperimentalDialects);
    assert_eq!(
        after.show_experimental_dialects,
        !before.show_experimental_dialects
    );
}

#[test]
fn test_set_arabic_and_japanese_scripts_update_the_active_branch() {
    use dialect_coach_shared::models::{ArabicScript, JapaneseScript};
    let state = UserState::new(Uuid::new_v4());
    let state = settings_after(&state, SettingsAction::SetArabicScript(ArabicScript::Ruqa));
    let japanese = SettingsAction::SetJapaneseScript(JapaneseScript::Romaji);
    let state = settings_after(&state, japanese);
    let options = &state.active_branch_settings().language_options;
    assert_eq!(options.arabic_script, ArabicScript::Ruqa);
    assert_eq!(options.japanese_script, JapaneseScript::Romaji);
}
