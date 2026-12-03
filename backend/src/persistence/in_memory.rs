#![allow(dead_code)]

use super::{UserPersistence, UserRecord, Verdict, answered, judged, saved_revision};
use anyhow::{Result, anyhow};
use dialect_coach_shared::{InviteCode, SaveGuard, SaveOutcome, UsageStats, User, UserState};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use uuid::Uuid;

/// In-memory implementation of UserPersistence for development and testing
///
/// This implementation stores user state in a HashMap in memory. Data is lost
/// when the server restarts. This is suitable for development but not for production.
pub struct InMemoryPersistence {
    state: Arc<Mutex<HashMap<Uuid, UserState>>>,
    users: Arc<Mutex<HashMap<String, UserRecord>>>,
    usage_stats: Arc<Mutex<HashMap<Uuid, UsageStats>>>,
    invite_codes: Arc<Mutex<HashMap<String, InviteCode>>>,
}

impl InMemoryPersistence {
    /// Create a new in-memory persistence instance
    pub fn new() -> Self {
        tracing::info!("Initializing in-memory user state storage");
        Self {
            state: Arc::new(Mutex::new(HashMap::new())),
            users: Arc::new(Mutex::new(HashMap::new())),
            usage_stats: Arc::new(Mutex::new(HashMap::new())),
            invite_codes: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Default for InMemoryPersistence {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl UserPersistence for InMemoryPersistence {
    async fn initialize(&self) -> Result<()> {
        tracing::info!("In-memory persistence initialized (no-op)");
        Ok(())
    }

    async fn save(&self, user_state: &UserState, guard: &SaveGuard) -> Result<SaveOutcome> {
        let user_id = user_state.user_id;
        let mut state = self.state.lock().await;
        let verdict = judged(state.get(&user_id), user_state, guard);
        if let Verdict::Write(next) | Verdict::Unchanged(next) = &verdict {
            state.insert(user_id, (**next).clone());
            tracing::debug!("Saved user state to in-memory storage: {}", user_id);
        }
        drop(state);
        answered(self, user_id, saved_revision(&verdict, true)).await
    }

    async fn load(&self, user_id: Uuid) -> Result<Option<UserState>> {
        let state = self.state.lock().await;
        let mut result = state.get(&user_id).cloned();

        if let Some(ref mut s) = result {
            drop(state);
            if let Some(stats) = self.load_usage_stats(user_id).await? {
                s.usage_stats = stats;
            }
        }

        tracing::debug!(
            "Loaded user state from in-memory storage: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn create_user(&self, user: &User, password_hash: String) -> Result<()> {
        if user.username.trim().is_empty() {
            return Err(anyhow!("Username cannot be empty"));
        }

        let mut users = self.users.lock().await;
        if users.contains_key(&user.username) {
            return Err(anyhow!("Username already exists"));
        }

        let record = UserRecord {
            user: user.clone(),
            password_hash,
        };
        users.insert(user.username.clone(), record);
        tracing::debug!("Created user: {}", user.username);
        Ok(())
    }

    async fn load_user_by_username(&self, username: &str) -> Result<Option<(User, String)>> {
        let users = self.users.lock().await;
        let result = users
            .get(username)
            .map(|record| (record.user.clone(), record.password_hash.clone()));
        tracing::debug!(
            "Loaded user by username: {} (found: {})",
            username,
            result.is_some()
        );
        Ok(result)
    }

    async fn load_user_by_id(&self, user_id: Uuid) -> Result<Option<User>> {
        let users = self.users.lock().await;
        let result = users
            .values()
            .find(|record| record.user.id == user_id)
            .map(|record| record.user.clone());
        tracing::debug!(
            "Loaded user by ID: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn save_usage_stats(&self, user_id: Uuid, usage_stats: &UsageStats) -> Result<()> {
        let mut stats = self.usage_stats.lock().await;
        stats.insert(user_id, usage_stats.clone());
        tracing::debug!("Saved usage stats to in-memory storage: {}", user_id);
        Ok(())
    }

    async fn load_usage_stats(&self, user_id: Uuid) -> Result<Option<UsageStats>> {
        let stats = self.usage_stats.lock().await;
        let result = stats.get(&user_id).cloned();
        tracing::debug!(
            "Loaded usage stats from in-memory storage: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn create_invite_code(&self, invite_code: &InviteCode) -> Result<()> {
        let mut codes = self.invite_codes.lock().await;
        codes.insert(invite_code.code.clone(), invite_code.clone());
        Ok(())
    }

    async fn load_invite_code(&self, code: &str) -> Result<Option<InviteCode>> {
        let codes = self.invite_codes.lock().await;
        Ok(codes.get(code).cloned())
    }

    async fn save_invite_code(&self, invite_code: &InviteCode) -> Result<()> {
        let mut codes = self.invite_codes.lock().await;
        codes.insert(invite_code.code.clone(), invite_code.clone());
        Ok(())
    }

    async fn list_invite_codes(&self) -> Result<Vec<InviteCode>> {
        let codes = self.invite_codes.lock().await;
        Ok(codes.values().cloned().collect())
    }

    async fn delete_invite_code(&self, code: &str) -> Result<()> {
        let mut codes = self.invite_codes.lock().await;
        codes.remove(code);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{guard, save_guard_checks as checks};
    use super::*;

    #[tokio::test]
    async fn test_save_and_load() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user_id = Uuid::new_v4();
        let user_state = UserState::new(user_id);

        // Save state
        persistence
            .save(&user_state, &guard(Uuid::new_v4(), &[], 1))
            .await
            .unwrap();

        // Load state
        let loaded = persistence.load(user_id).await.unwrap();
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().user_id, user_id);
    }

    #[tokio::test]
    async fn test_first_save_is_revision_one() {
        checks::first_save_is_revision_one(&InMemoryPersistence::new()).await;
    }

    #[tokio::test]
    async fn test_save_on_the_stored_revision_is_accepted() {
        checks::save_on_the_stored_revision_is_accepted(&InMemoryPersistence::new()).await;
    }

    #[tokio::test]
    async fn test_save_from_the_writing_tab_is_accepted() {
        checks::save_from_the_writing_tab_is_accepted(&InMemoryPersistence::new()).await;
    }

    #[tokio::test]
    async fn test_stale_save_from_another_tab_is_refused() {
        checks::stale_save_from_another_tab_is_refused(&InMemoryPersistence::new()).await;
    }

    #[tokio::test]
    async fn test_load_nonexistent() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user_id = Uuid::new_v4();
        let loaded = persistence.load(user_id).await.unwrap();
        assert!(loaded.is_none());
    }

    async fn put(p: &InMemoryPersistence, state: &UserState, tab: Uuid, seq: u64) {
        p.save(state, &guard(tab, &[], seq)).await.unwrap();
    }

    #[tokio::test]
    async fn test_save_replaces_existing() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let (user_id, tab) = (Uuid::new_v4(), Uuid::new_v4());
        let mut user_state = UserState::new(user_id);
        put(&persistence, &user_state, tab, 1).await;

        user_state.tts_enabled = true;
        put(&persistence, &user_state, tab, 2).await;

        let loaded = persistence.load(user_id).await.unwrap();
        assert!(loaded.unwrap().tts_enabled);
    }

    #[tokio::test]
    async fn test_multiple_users() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let state_1 = UserState::new(Uuid::new_v4());
        let state_2 = UserState::new(Uuid::new_v4());
        put(&persistence, &state_1, Uuid::new_v4(), 1).await;
        put(&persistence, &state_2, Uuid::new_v4(), 1).await;

        let loaded_1 = persistence.load(state_1.user_id).await.unwrap();
        let loaded_2 = persistence.load(state_2.user_id).await.unwrap();
        assert_eq!(loaded_1.unwrap().user_id, state_1.user_id);
        assert_eq!(loaded_2.unwrap().user_id, state_2.user_id);
    }

    #[tokio::test]
    async fn test_create_user_success() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user = User::new(
            Uuid::new_v4(),
            "testuser".to_string(),
            "test@example.com".to_string(),
        );
        let result = persistence.create_user(&user, "somehash".to_string()).await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_create_user_duplicate_username() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user1 = User::new(
            Uuid::new_v4(),
            "duplicate".to_string(),
            "user1@example.com".to_string(),
        );
        let user2 = User::new(
            Uuid::new_v4(),
            "duplicate".to_string(),
            "user2@example.com".to_string(),
        );

        persistence
            .create_user(&user1, "hash1".to_string())
            .await
            .unwrap();
        let result = persistence.create_user(&user2, "hash2".to_string()).await;

        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("already exists"));
    }

    #[tokio::test]
    async fn test_load_user_by_username_found() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user_id = Uuid::new_v4();
        let user = User::new(
            user_id,
            "alice".to_string(),
            "alice@example.com".to_string(),
        );
        persistence
            .create_user(&user, "alicehash".to_string())
            .await
            .unwrap();

        let loaded = persistence.load_user_by_username("alice").await.unwrap();
        assert!(loaded.is_some());
        let (loaded_user, hash) = loaded.unwrap();
        assert_eq!(loaded_user.id, user_id);
        assert_eq!(loaded_user.username, "alice");
        assert_eq!(hash, "alicehash");
    }

    #[tokio::test]
    async fn test_load_user_by_username_not_found() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let loaded = persistence
            .load_user_by_username("nonexistent")
            .await
            .unwrap();
        assert!(loaded.is_none());
    }

    #[tokio::test]
    async fn test_load_user_by_id_found() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user = User::new(
            Uuid::new_v4(),
            "testuser".to_string(),
            "test@example.com".to_string(),
        );
        let user_id = user.id;
        persistence
            .create_user(&user, "password_hash".to_string())
            .await
            .unwrap();

        let loaded = persistence.load_user_by_id(user_id).await.unwrap();
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().id, user_id);
    }

    #[tokio::test]
    async fn test_load_user_by_id_not_found() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user_id = Uuid::new_v4();
        let loaded = persistence.load_user_by_id(user_id).await.unwrap();
        assert!(loaded.is_none());
    }

    #[tokio::test]
    async fn test_create_user_empty_username() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user = User::new(
            Uuid::new_v4(),
            "".to_string(),
            "test@example.com".to_string(),
        );
        let result = persistence.create_user(&user, "hash".to_string()).await;

        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("cannot be empty"));
    }

    #[tokio::test]
    async fn test_save_and_load_usage_stats() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user_id = Uuid::new_v4();
        let mut stats = UsageStats::default();
        stats
            .response_events
            .push(dialect_coach_shared::models::AgentUsage {
                timestamp: 1000,
                input_tokens: 100,
                output_tokens: 50,
                is_retry: false,
                is_estimate: false,
                provider: "anthropic".to_string(),
                model: "claude-test".to_string(),
            });

        persistence.save_usage_stats(user_id, &stats).await.unwrap();

        let loaded = persistence.load_usage_stats(user_id).await.unwrap();
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().response_count(), 1);
    }

    #[tokio::test]
    async fn test_load_usage_stats_nonexistent() {
        let persistence = InMemoryPersistence::new();
        persistence.initialize().await.unwrap();

        let user_id = Uuid::new_v4();
        let loaded = persistence.load_usage_stats(user_id).await.unwrap();
        assert!(loaded.is_none());
    }

    #[tokio::test]
    async fn test_restored_copy_is_accepted_when_its_page_was_the_last_writer() {
        let p = InMemoryPersistence::new();
        checks::restored_copy_is_accepted_when_its_page_was_the_last_writer(&p).await;
    }

    #[tokio::test]
    async fn test_restored_copy_is_refused_when_another_tab_saved_since() {
        let p = InMemoryPersistence::new();
        checks::restored_copy_is_refused_when_another_tab_saved_since(&p).await;
    }

    #[tokio::test]
    async fn test_old_page_id_is_retired_after_one_restored_save() {
        let p = InMemoryPersistence::new();
        checks::old_page_id_is_retired_after_one_restored_save(&p).await;
    }

    #[tokio::test]
    async fn test_restored_save_is_followed_by_a_pipelined_save() {
        let p = InMemoryPersistence::new();
        checks::restored_save_is_followed_by_a_pipelined_save(&p).await;
    }

    #[tokio::test]
    async fn test_older_save_from_the_writing_tab_is_refused() {
        let p = InMemoryPersistence::new();
        checks::older_save_from_the_writing_tab_is_refused(&p).await;
    }

    #[tokio::test]
    async fn test_lost_restored_save_redone_is_accepted() {
        let p = InMemoryPersistence::new();
        checks::lost_restored_save_redone_is_accepted(&p).await;
    }

    #[tokio::test]
    async fn test_restored_copy_naming_its_own_page_obeys_the_seq_rule() {
        let p = InMemoryPersistence::new();
        checks::restored_copy_naming_its_own_page_obeys_the_seq_rule(&p).await;
    }

    #[tokio::test]
    async fn test_double_reload_naming_both_pages_is_accepted() {
        let p = InMemoryPersistence::new();
        checks::double_reload_naming_both_pages_is_accepted(&p).await;
    }

    #[tokio::test]
    async fn test_list_naming_no_stored_writer_is_refused() {
        let p = InMemoryPersistence::new();
        checks::list_naming_no_stored_writer_is_refused(&p).await;
    }

    #[tokio::test]
    async fn test_unchanged_save_records_order_without_changing_content() {
        let p = InMemoryPersistence::new();
        checks::unchanged_save_records_order_without_changing_content(&p).await;
    }

    #[tokio::test]
    async fn test_reordered_unchanged_save_refuses_older_edit() {
        checks::reordered_unchanged_save_refuses_older_edit(&InMemoryPersistence::new()).await;
    }

    #[tokio::test]
    async fn test_idle_page_older_edit_cannot_use_matching_base() {
        checks::idle_page_older_edit_cannot_use_matching_base(&InMemoryPersistence::new()).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_concurrent_saves_keep_the_newest_page_sequence() {
        checks::concurrent_saves_keep_the_newest_page_sequence(
            Arc::new(InMemoryPersistence::new()),
        )
        .await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_concurrent_tabs_accept_only_one_content_write() {
        checks::concurrent_tabs_accept_only_one_content_write(Arc::new(InMemoryPersistence::new()))
            .await;
    }

    #[tokio::test]
    async fn test_idle_tabs_unchanged_resave_does_not_refuse_the_next_edit() {
        let p = InMemoryPersistence::new();
        checks::idle_tabs_unchanged_resave_does_not_refuse_the_next_edit(&p).await;
    }

    #[tokio::test]
    async fn test_populated_account_unchanged_resave_is_unchanged() {
        let p = InMemoryPersistence::new();
        checks::populated_account_unchanged_resave_is_unchanged(&p).await;
    }
}
