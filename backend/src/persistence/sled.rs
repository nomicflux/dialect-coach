use super::{UserPersistence, UserRecord, Verdict, answered, judged, saved_revision};
use anyhow::{Result, anyhow};
use dialect_coach_shared::{
    CURRENT_USER_STATE_VERSION, CURRENT_USER_VERSION, InviteCode, SaveGuard, SaveOutcome,
    UsageStats, User, UserState, UserStateVersion, UserVersion, VersionedData,
    migrate_user_state_to_current, migrate_user_to_current,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub struct SledPersistence {
    db: sled::Db,
}

impl SledPersistence {
    pub fn new(path: &str) -> Result<Self> {
        let abs_path = std::fs::canonicalize(std::path::Path::new(path).parent().unwrap())
            .unwrap_or_else(|_| std::path::PathBuf::from(path));
        tracing::info!(
            "Initializing sled database at: {} (resolved: {:?})",
            path,
            abs_path
        );
        let db = sled::open(path)?;
        Ok(Self { db })
    }

    fn users_tree(&self) -> Result<sled::Tree> {
        Ok(self.db.open_tree("users")?)
    }

    fn user_states_tree(&self) -> Result<sled::Tree> {
        Ok(self.db.open_tree("user_states")?)
    }

    fn usage_stats_tree(&self) -> Result<sled::Tree> {
        Ok(self.db.open_tree("usage_stats")?)
    }

    fn invite_codes_tree(&self) -> Result<sled::Tree> {
        Ok(self.db.open_tree("invite_codes")?)
    }
}

fn serialize_to_json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(value)?)
}

fn deserialize_from_json<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_slice(bytes)?)
}

fn serialize_versioned_user_state(state: &UserState) -> Result<Vec<u8>> {
    let wrapper = VersionedData {
        version: CURRENT_USER_STATE_VERSION,
        data: serde_json::to_value(state)?,
    };
    Ok(serde_json::to_vec(&wrapper)?)
}

fn deserialize_versioned_user_state(bytes: &[u8]) -> Result<UserState> {
    let wrapper: VersionedData<UserStateVersion> = serde_json::from_slice(bytes)?;
    // Pass raw JSON to migration, deserialize after
    migrate_user_state_to_current(wrapper.version, wrapper.data)
        .map_err(|e| anyhow::anyhow!("Migration failed: {}", e))
}

type StoredCopy = (Option<sled::IVec>, Option<UserState>);

fn read_stored(tree: &sled::Tree, user_id: Uuid) -> Result<StoredCopy> {
    let bytes = tree.get(user_id.to_string().as_bytes())?;
    let state = bytes
        .as_deref()
        .map(deserialize_versioned_user_state)
        .transpose()?;
    Ok((bytes, state))
}

fn swap_state(tree: &sled::Tree, stored: Option<sled::IVec>, next: &UserState) -> Result<bool> {
    let key = next.user_id.to_string();
    let value = serialize_versioned_user_state(next)?;
    Ok(tree
        .compare_and_swap(key.as_bytes(), stored, Some(value))?
        .is_ok())
}

#[derive(Debug, PartialEq)]
enum Swap {
    Raced,
    Answered(Option<u64>),
}

fn swap_if_accepted(tree: &sled::Tree, incoming: &UserState, guard: &SaveGuard) -> Result<Swap> {
    let (bytes, stored) = read_stored(tree, incoming.user_id)?;
    let verdict = judged(stored.as_ref(), incoming, guard);
    if let Verdict::Write(next) | Verdict::Unchanged(next) = &verdict {
        if !swap_state(tree, bytes, next)? {
            return Ok(Swap::Raced);
        }
        log_plans(next);
        tracing::debug!("Saved user state to sled: {}", next.user_id);
    }
    Ok(Swap::Answered(saved_revision(&verdict, true)))
}

fn log_plans(state: &UserState) {
    // DEBUG: Log plans written to disk
    for plan in state.language_plans.iter() {
        tracing::info!("Sled persisting plan: {} (id: {})", plan.title, plan.id);
    }
}

fn serialize_versioned_user_record(user: &User, password_hash: &str) -> Result<Vec<u8>> {
    let record = UserRecord {
        user: user.clone(),
        password_hash: password_hash.to_string(),
    };
    let wrapper = VersionedData {
        version: CURRENT_USER_VERSION,
        data: serde_json::to_value(record)?,
    };
    Ok(serde_json::to_vec(&wrapper)?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawUserRecord {
    user: serde_json::Value,
    password_hash: String,
}

fn deserialize_versioned_user_record(bytes: &[u8]) -> Result<(User, String)> {
    let wrapper: VersionedData<UserVersion> = serde_json::from_slice(bytes)?;
    let record: RawUserRecord = serde_json::from_value(wrapper.data)?;
    let user = migrate_user_to_current(wrapper.version, record.user);
    Ok((user, record.password_hash))
}

fn log_stored_codes(tree: &sled::Tree, code: &str) {
    tracing::info!(
        "Loading invite code: '{}' (len: {}, bytes: {:?})",
        code,
        code.len(),
        code.as_bytes()
    );

    // Debug: List all codes in tree
    tracing::info!("All codes in database:");
    for (key, _) in tree.iter().flatten() {
        let key_str = String::from_utf8_lossy(&key);
        tracing::info!(
            "  - '{}' (len: {}, bytes: {:?})",
            key_str,
            key.len(),
            &key[..]
        );
    }
}

#[async_trait::async_trait]
impl UserPersistence for SledPersistence {
    async fn initialize(&self) -> Result<()> {
        tracing::info!("Sled persistence initialized");
        Ok(())
    }

    async fn save(&self, user_state: &UserState, guard: &SaveGuard) -> Result<SaveOutcome> {
        let tree = self.user_states_tree()?;
        loop {
            match swap_if_accepted(&tree, user_state, guard)? {
                Swap::Raced => continue,
                Swap::Answered(saved) => return answered(self, user_state.user_id, saved).await,
            }
        }
    }

    async fn load(&self, user_id: Uuid) -> Result<Option<UserState>> {
        let tree = self.user_states_tree()?;
        let key = user_id.to_string();
        let mut result: Option<UserState> = tree
            .get(key.as_bytes())?
            .map(|bytes| deserialize_versioned_user_state(&bytes))
            .transpose()?;

        if let Some(ref mut state) = result
            && let Some(stats) = self.load_usage_stats(user_id).await?
        {
            state.usage_stats = stats;
        }

        tracing::debug!(
            "Loaded user state from sled: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn create_user(&self, user: &User, password_hash: String) -> Result<()> {
        if user.username.trim().is_empty() {
            return Err(anyhow!("Username cannot be empty"));
        }

        let tree = self.users_tree()?;
        if tree.contains_key(user.username.as_bytes())? {
            return Err(anyhow!("Username already exists"));
        }

        let value = serialize_versioned_user_record(user, &password_hash)?;
        tree.insert(user.username.as_bytes(), value)?;
        tracing::debug!("Created user: {}", user.username);
        Ok(())
    }

    async fn load_user_by_username(&self, username: &str) -> Result<Option<(User, String)>> {
        let tree = self.users_tree()?;
        let result = tree
            .get(username.as_bytes())?
            .map(|bytes| deserialize_versioned_user_record(&bytes))
            .transpose()?;
        tracing::debug!(
            "Loaded user by username: {} (found: {})",
            username,
            result.is_some()
        );
        Ok(result)
    }

    async fn load_user_by_id(&self, user_id: Uuid) -> Result<Option<User>> {
        let tree = self.users_tree()?;
        for item in tree.iter() {
            let (_key, bytes) = item?;
            let (user, _) = deserialize_versioned_user_record(&bytes)?;
            if user.id == user_id {
                tracing::debug!("Loaded user by ID: {} (found)", user_id);
                return Ok(Some(user));
            }
        }
        tracing::debug!("Loaded user by ID: {} (not found)", user_id);
        Ok(None)
    }

    async fn save_usage_stats(&self, user_id: Uuid, usage_stats: &UsageStats) -> Result<()> {
        let tree = self.usage_stats_tree()?;
        let key = user_id.to_string();
        let value = serialize_to_json(usage_stats)?;
        tree.insert(key.as_bytes(), value)?;
        tracing::debug!("Saved usage stats to sled: {}", user_id);
        Ok(())
    }

    async fn load_usage_stats(&self, user_id: Uuid) -> Result<Option<UsageStats>> {
        let tree = self.usage_stats_tree()?;
        let key = user_id.to_string();
        let result = tree
            .get(key.as_bytes())?
            .map(|bytes| deserialize_from_json(&bytes))
            .transpose()?;
        tracing::debug!(
            "Loaded usage stats from sled: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn create_invite_code(&self, invite_code: &InviteCode) -> Result<()> {
        let tree = self.invite_codes_tree()?;
        let value = serialize_to_json(invite_code)?;
        tree.insert(invite_code.code.as_bytes(), value)?;
        Ok(())
    }

    async fn load_invite_code(&self, code: &str) -> Result<Option<InviteCode>> {
        let tree = self.invite_codes_tree()?;
        log_stored_codes(&tree, code);

        let result = tree
            .get(code.as_bytes())?
            .map(|bytes| deserialize_from_json(&bytes))
            .transpose()?;

        tracing::info!(
            "Load result: {}",
            if result.is_some() {
                "FOUND"
            } else {
                "NOT FOUND"
            }
        );
        Ok(result)
    }

    async fn save_invite_code(&self, invite_code: &InviteCode) -> Result<()> {
        let tree = self.invite_codes_tree()?;
        let value = serialize_to_json(invite_code)?;
        tree.insert(invite_code.code.as_bytes(), value)?;
        Ok(())
    }

    async fn list_invite_codes(&self) -> Result<Vec<InviteCode>> {
        let tree = self.invite_codes_tree()?;
        let mut codes = Vec::new();
        for item in tree.iter() {
            let (_key, bytes) = item?;
            let code: InviteCode = deserialize_from_json(&bytes)?;
            codes.push(code);
        }
        Ok(codes)
    }

    async fn delete_invite_code(&self, code: &str) -> Result<()> {
        let tree = self.invite_codes_tree()?;
        tree.remove(code.as_bytes())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{guard, save_guard_checks as checks};
    use super::*;
    use std::sync::Arc;

    fn persistence() -> (SledPersistence, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        (SledPersistence::new(path.to_str().unwrap()).unwrap(), dir)
    }

    #[tokio::test]
    async fn test_first_save_is_revision_one() {
        let (sled, _dir) = persistence();
        checks::first_save_is_revision_one(&sled).await;
    }

    #[tokio::test]
    async fn test_save_on_the_stored_revision_is_accepted() {
        let (sled, _dir) = persistence();
        checks::save_on_the_stored_revision_is_accepted(&sled).await;
    }

    #[tokio::test]
    async fn test_save_from_the_writing_tab_is_accepted() {
        let (sled, _dir) = persistence();
        checks::save_from_the_writing_tab_is_accepted(&sled).await;
    }

    #[tokio::test]
    async fn test_stale_save_from_another_tab_is_refused() {
        let (sled, _dir) = persistence();
        checks::stale_save_from_another_tab_is_refused(&sled).await;
    }

    #[test]
    fn test_swap_state_fails_when_the_stored_bytes_changed() {
        let (sled, _dir) = persistence();
        let tree = sled.user_states_tree().unwrap();
        let state = UserState::new(Uuid::new_v4());
        assert!(swap_state(&tree, None, &state).unwrap());
        assert!(!swap_state(&tree, None, &state).unwrap());
    }

    #[tokio::test]
    async fn test_restored_copy_is_accepted_when_its_page_was_the_last_writer() {
        let (sled, _dir) = persistence();
        checks::restored_copy_is_accepted_when_its_page_was_the_last_writer(&sled).await;
    }

    #[tokio::test]
    async fn test_restored_copy_is_refused_when_another_tab_saved_since() {
        let (sled, _dir) = persistence();
        checks::restored_copy_is_refused_when_another_tab_saved_since(&sled).await;
    }

    #[tokio::test]
    async fn test_old_page_id_is_retired_after_one_restored_save() {
        let (sled, _dir) = persistence();
        checks::old_page_id_is_retired_after_one_restored_save(&sled).await;
    }

    #[tokio::test]
    async fn test_restored_save_is_followed_by_a_pipelined_save() {
        let (sled, _dir) = persistence();
        checks::restored_save_is_followed_by_a_pipelined_save(&sled).await;
    }

    #[test]
    fn test_swap_if_accepted_writes_then_refuses_an_older_save_of_the_same_page() {
        let (sled, _dir) = persistence();
        let tree = sled.user_states_tree().unwrap();
        let (mut state, tab) = (UserState::new(Uuid::new_v4()), Uuid::new_v4());
        let written = swap_if_accepted(&tree, &state, &guard(tab, &[], 2)).unwrap();
        assert_eq!(written, Swap::Answered(Some(1)));
        state.tts_enabled = true;
        let older = swap_if_accepted(&tree, &state, &guard(tab, &[], 1)).unwrap();
        assert_eq!(older, Swap::Answered(None));
    }

    #[test]
    fn test_swap_if_accepted_persists_an_unchanged_saves_ordering() {
        let (sled, _dir) = persistence();
        let tree = sled.user_states_tree().unwrap();
        let state = UserState::new(Uuid::new_v4());
        let writer = Uuid::new_v4();
        swap_if_accepted(&tree, &state, &guard(writer, &[], 1)).unwrap();
        let before = tree.get(state.user_id.to_string()).unwrap();
        let tab = Uuid::new_v4();
        let again = swap_if_accepted(&tree, &state, &guard(tab, &[], 1)).unwrap();
        assert_eq!(again, Swap::Answered(Some(1)));
        assert_ne!(tree.get(state.user_id.to_string()).unwrap(), before);
        let after = read_stored(&tree, state.user_id).unwrap().1.unwrap();
        assert_eq!((after.revision, after.revised_by), (1, Some(writer)));
        assert_eq!(after.save_sequences.get(&tab), Some(&1));
    }

    #[tokio::test]
    async fn test_older_save_from_the_writing_tab_is_refused() {
        let (sled, _dir) = persistence();
        checks::older_save_from_the_writing_tab_is_refused(&sled).await;
    }

    #[tokio::test]
    async fn test_lost_restored_save_redone_is_accepted() {
        let (sled, _dir) = persistence();
        checks::lost_restored_save_redone_is_accepted(&sled).await;
    }

    #[tokio::test]
    async fn test_restored_copy_naming_its_own_page_obeys_the_seq_rule() {
        let (sled, _dir) = persistence();
        checks::restored_copy_naming_its_own_page_obeys_the_seq_rule(&sled).await;
    }

    #[tokio::test]
    async fn test_double_reload_naming_both_pages_is_accepted() {
        let (sled, _dir) = persistence();
        checks::double_reload_naming_both_pages_is_accepted(&sled).await;
    }

    #[tokio::test]
    async fn test_list_naming_no_stored_writer_is_refused() {
        let (sled, _dir) = persistence();
        checks::list_naming_no_stored_writer_is_refused(&sled).await;
    }

    #[tokio::test]
    async fn test_unchanged_save_records_order_without_changing_content() {
        let (sled, _dir) = persistence();
        checks::unchanged_save_records_order_without_changing_content(&sled).await;
    }

    #[tokio::test]
    async fn test_reordered_unchanged_save_refuses_older_edit() {
        let (sled, _dir) = persistence();
        checks::reordered_unchanged_save_refuses_older_edit(&sled).await;
    }

    #[tokio::test]
    async fn test_idle_page_older_edit_cannot_use_matching_base() {
        let (sled, _dir) = persistence();
        checks::idle_page_older_edit_cannot_use_matching_base(&sled).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_concurrent_saves_keep_the_newest_page_sequence() {
        let (sled, _dir) = persistence();
        checks::concurrent_saves_keep_the_newest_page_sequence(Arc::new(sled)).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_concurrent_tabs_accept_only_one_content_write() {
        let (sled, _dir) = persistence();
        checks::concurrent_tabs_accept_only_one_content_write(Arc::new(sled)).await;
    }

    #[tokio::test]
    async fn test_unchanged_order_survives_reopen() {
        let (sled, dir) = persistence();
        let (state, tab) = (UserState::new(Uuid::new_v4()), Uuid::new_v4());
        sled.save(&state, &guard(tab, &[], 1)).await.unwrap();
        sled.save(&state, &guard(tab, &[], 3)).await.unwrap();
        sled.db.flush().unwrap();
        drop(sled);
        let path = dir.path().join("db");
        let reopened = SledPersistence::new(path.to_str().unwrap()).unwrap();
        let mut older = state.clone();
        older.tts_enabled = true;
        let result = reopened.save(&older, &guard(tab, &[], 2)).await.unwrap();
        assert!(matches!(result, SaveOutcome::Stale(_)));
        let after = reopened.load(state.user_id).await.unwrap().unwrap();
        assert!(!after.tts_enabled);
    }

    #[tokio::test]
    async fn test_idle_tabs_unchanged_resave_does_not_refuse_the_next_edit() {
        let (sled, _dir) = persistence();
        checks::idle_tabs_unchanged_resave_does_not_refuse_the_next_edit(&sled).await;
    }

    #[tokio::test]
    async fn test_populated_account_unchanged_resave_is_unchanged() {
        let (sled, _dir) = persistence();
        checks::populated_account_unchanged_resave_is_unchanged(&sled).await;
    }
}
