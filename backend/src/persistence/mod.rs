pub mod in_memory;
pub mod postgres;
pub mod sled;

use anyhow::Result;
use dialect_coach_shared::{
    InviteCode, SaveGuard, SaveOutcome, UsageStats, User, UserState, accepts_save, is_unchanged,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

pub use postgres::PostgresPersistence;
pub use sled::SledPersistence;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct UserRecord {
    pub user: User,
    pub password_hash: String,
}

/// Trait for persisting user state
///
/// Implementations can use any storage backend and handle their own interior mutability.
/// This trait is designed to be used with `Arc<dyn UserPersistence>` for shared access
/// across async tasks.
///
/// # Example
///
/// ```ignore
/// async fn example(persistence: Arc<dyn UserPersistence>) -> Result<()> {
///     // Initialize storage
///     persistence.initialize().await?;
///
///     // Save user state
///     let user_state = UserState::new(user_id);
///     persistence.save(&user_state, &guard).await?;
///
///     // Load user state
///     if let Some(state) = persistence.load(user_id).await? {
///         println!("Loaded state for user: {}", state.user_id);
///     }
///
///     Ok(())
/// }
/// ```
#[async_trait::async_trait]
pub trait UserPersistence: Send + Sync {
    /// Initialize the persistence layer
    ///
    /// Called once at startup to set up storage. Implementations may use this to:
    /// - Load data from disk
    /// - Connect to database
    /// - Verify storage is accessible
    /// - Perform migrations
    ///
    /// # Errors
    ///
    /// Returns an error if initialization fails (e.g., cannot access storage)
    async fn initialize(&self) -> Result<()>;

    /// Save user state
    ///
    /// Saves the complete user state, replacing the stored copy, when the save is
    /// accepted: nothing is stored, it is built on the stored revision, `tab`
    /// wrote the stored copy with a lower `seq`, or one of the `restores` pages wrote it.
    /// An older or equal sequence from the same page is refused. The decision and
    /// write are atomic per account, including an unchanged save's page sequence.
    /// An unchanged save preserves content, revision and writer; a changed save
    /// stores revision `stored + 1` and `tab` as its writer.
    ///
    /// # Arguments
    ///
    /// * `user_state` - The user state to save, carrying the revision it is built on
    /// * `guard` - The saving tab, the pages it restores and its save counter
    ///
    /// # Returns
    ///
    /// - `SaveOutcome::Saved` with the stored revision (unchanged on an unchanged save)
    /// - `SaveOutcome::Stale` with the stored copy, when the save is refused
    ///
    /// # Errors
    ///
    /// Returns an error if the save operation fails
    async fn save(&self, user_state: &UserState, guard: &SaveGuard) -> Result<SaveOutcome>;

    /// Load user state by user ID
    ///
    /// # Arguments
    ///
    /// * `user_id` - The UUID of the user to load
    ///
    /// # Returns
    ///
    /// - `Ok(Some(UserState))` if the user exists
    /// - `Ok(None)` if the user does not exist
    /// - `Err(_)` if the load operation fails
    ///
    /// # Errors
    ///
    /// Returns an error if the load operation fails (but not if user is not found)
    async fn load(&self, user_id: Uuid) -> Result<Option<UserState>>;

    /// Create a new user
    ///
    /// Saves the user to persistent storage. If a user with this username already exists,
    /// should return an error.
    ///
    /// # Arguments
    ///
    /// * `user` - The user to create
    /// * `password_hash` - The bcrypt hash of the user's password
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - A user with this username already exists
    /// - The username is empty
    /// - The create operation fails
    async fn create_user(&self, user: &User, password_hash: String) -> Result<()>;

    /// Load user by username
    ///
    /// # Arguments
    ///
    /// * `username` - The username to search for
    ///
    /// # Returns
    ///
    /// - `Ok(Some((User, String)))` if the user exists, returns user and password hash
    /// - `Ok(None)` if the user does not exist
    /// - `Err(_)` if the load operation fails
    ///
    /// # Errors
    ///
    /// Returns an error if the load operation fails (but not if user is not found)
    async fn load_user_by_username(&self, username: &str) -> Result<Option<(User, String)>>;

    /// Load user by user ID
    ///
    /// # Arguments
    ///
    /// * `user_id` - The UUID of the user to load
    ///
    /// # Returns
    ///
    /// - `Ok(Some(User))` if the user exists
    /// - `Ok(None)` if the user does not exist
    /// - `Err(_)` if the load operation fails
    ///
    /// # Errors
    ///
    /// Returns an error if the load operation fails (but not if user is not found)
    async fn load_user_by_id(&self, user_id: Uuid) -> Result<Option<User>>;

    /// Save usage stats for a user
    ///
    /// Saves only the usage statistics separately from UserState.
    /// This is called frequently during API operations to track usage.
    ///
    /// # Arguments
    ///
    /// * `user_id` - The UUID of the user
    /// * `usage_stats` - The usage statistics to save
    ///
    /// # Errors
    ///
    /// Returns an error if the save operation fails
    async fn save_usage_stats(&self, user_id: Uuid, usage_stats: &UsageStats) -> Result<()>;

    /// Load usage stats for a user
    ///
    /// # Arguments
    ///
    /// * `user_id` - The UUID of the user
    ///
    /// # Returns
    ///
    /// - `Ok(Some(UsageStats))` if stats exist
    /// - `Ok(None)` if no stats exist (return default)
    /// - `Err(_)` if the load operation fails
    ///
    /// # Errors
    ///
    /// Returns an error if the load operation fails (but not if stats don't exist)
    async fn load_usage_stats(&self, user_id: Uuid) -> Result<Option<UsageStats>>;

    async fn create_invite_code(&self, invite_code: &InviteCode) -> Result<()>;

    async fn load_invite_code(&self, code: &str) -> Result<Option<InviteCode>>;

    async fn save_invite_code(&self, invite_code: &InviteCode) -> Result<()>;

    async fn list_invite_codes(&self) -> Result<Vec<InviteCode>>;

    async fn delete_invite_code(&self, code: &str) -> Result<()>;
}

#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    Refused,
    Unchanged(Box<UserState>),
    Write(Box<UserState>),
}

fn with_sequence(mut state: UserState, stored: Option<&UserState>, guard: &SaveGuard) -> UserState {
    state.save_sequences = stored.map_or_else(Default::default, |s| s.save_sequences.clone());
    state.save_sequences.insert(guard.tab, guard.seq);
    state
}

fn stamped(stored: Option<&UserState>, incoming: &UserState, guard: &SaveGuard) -> UserState {
    with_sequence(
        UserState {
            revision: stored.map_or(0, |s| s.revision) + 1,
            revised_by: Some(guard.tab),
            revised_seq: guard.seq,
            usage_stats: UsageStats::default(),
            ..incoming.clone()
        },
        stored,
        guard,
    )
}

pub(crate) fn judged(
    stored: Option<&UserState>,
    incoming: &UserState,
    guard: &SaveGuard,
) -> Verdict {
    if let Some(current) = stored.filter(|current| is_unchanged(current, incoming)) {
        if !accepts_save(stored, current.revision, guard) {
            return Verdict::Refused;
        }
        return Verdict::Unchanged(Box::new(with_sequence(current.clone(), stored, guard)));
    }
    if !accepts_save(stored, incoming.revision, guard) {
        return Verdict::Refused;
    }
    Verdict::Write(Box::new(stamped(stored, incoming, guard)))
}

pub(crate) fn saved_revision(verdict: &Verdict, written: bool) -> Option<u64> {
    match verdict {
        Verdict::Refused => None,
        Verdict::Unchanged(next) | Verdict::Write(next) => written.then_some(next.revision),
    }
}

async fn stale(persistence: &dyn UserPersistence, user_id: Uuid) -> Result<SaveOutcome> {
    let stored = persistence
        .load(user_id)
        .await?
        .expect("a refused save has a stored copy");
    Ok(SaveOutcome::Stale(Box::new(stored)))
}

pub(crate) async fn answered(
    persistence: &dyn UserPersistence,
    user_id: Uuid,
    saved: Option<u64>,
) -> Result<SaveOutcome> {
    match saved {
        Some(revision) => Ok(SaveOutcome::Saved { revision }),
        None => stale(persistence, user_id).await,
    }
}

pub async fn create_persistence(
    database_url: Option<&str>,
    db_path: &str,
) -> Result<Arc<dyn UserPersistence>> {
    if let Some(url) = database_url {
        let pool = sqlx::PgPool::connect(url).await?;
        Ok(Arc::new(PostgresPersistence::new(pool)))
    } else {
        Ok(Arc::new(SledPersistence::new(db_path)?))
    }
}

#[cfg(test)]
pub(crate) fn guard(tab: Uuid, restores: &[Uuid], seq: u64) -> SaveGuard {
    SaveGuard {
        tab,
        restores: restores.to_vec(),
        seq,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored_by(tab: Uuid, revision: u64) -> UserState {
        let mut state = UserState::new(Uuid::new_v4());
        state.revision = revision;
        state.revised_by = Some(tab);
        state
    }

    fn edited(stored: &UserState, revision: u64) -> UserState {
        let mut incoming = stored.clone();
        incoming.tts_enabled = !stored.tts_enabled;
        incoming.revision = revision;
        incoming
    }

    fn written(verdict: Verdict) -> UserState {
        let Verdict::Write(next) = verdict else {
            panic!("the save is written");
        };
        *next
    }

    #[test]
    fn test_first_save_is_revision_one_by_the_tab() {
        let tab = Uuid::new_v4();
        let incoming = UserState::new(Uuid::new_v4());
        let next = written(judged(None, &incoming, &guard(tab, &[], 1)));
        assert_eq!((next.revision, next.revised_by), (1, Some(tab)));
    }

    #[test]
    fn test_save_on_the_stored_revision_advances_it() {
        let stored = stored_by(Uuid::new_v4(), 3);
        let tab = Uuid::new_v4();
        let next = written(judged(
            Some(&stored),
            &edited(&stored, 3),
            &guard(tab, &[], 1),
        ));
        assert_eq!((next.revision, next.revised_by), (4, Some(tab)));
        assert!(next.tts_enabled);
    }

    #[test]
    fn test_save_from_the_writing_tab_advances_the_stored_revision() {
        let tab = Uuid::new_v4();
        let stored = stored_by(tab, 5);
        let next = written(judged(
            Some(&stored),
            &edited(&stored, 2),
            &guard(tab, &[], 1),
        ));
        assert_eq!(next.revision, 6);
    }

    #[test]
    fn test_restored_copy_is_stored_as_the_restoring_page() {
        let (page, new_page) = (Uuid::new_v4(), Uuid::new_v4());
        let stored = stored_by(page, 5);
        let verdict = judged(
            Some(&stored),
            &edited(&stored, 2),
            &guard(new_page, &[page], 1),
        );
        let next = written(verdict);
        assert_eq!((next.revision, next.revised_by), (6, Some(new_page)));
    }

    #[test]
    fn test_stored_record_carries_the_pages_save_counter() {
        let tab = Uuid::new_v4();
        let incoming = UserState::new(Uuid::new_v4());
        let next = written(judged(None, &incoming, &guard(tab, &[], 7)));
        assert_eq!((next.revised_by, next.revised_seq), (Some(tab), 7));
    }

    #[test]
    fn test_older_save_from_the_page_that_wrote_the_stored_copy_is_refused() {
        let tab = Uuid::new_v4();
        let mut stored = stored_by(tab, 5);
        stored.revised_seq = 4;
        let verdict = judged(Some(&stored), &edited(&stored, 2), &guard(tab, &[], 3));
        assert_eq!(verdict, Verdict::Refused);
    }

    #[test]
    fn test_older_copy_from_another_tab_is_refused() {
        let stored = stored_by(Uuid::new_v4(), 5);
        let verdict = judged(
            Some(&stored),
            &edited(&stored, 4),
            &guard(Uuid::new_v4(), &[], 1),
        );
        assert_eq!(verdict, Verdict::Refused);
    }

    #[test]
    fn test_unchanged_save_records_the_page_without_changing_content_revision_or_writer() {
        let stored = stored_by(Uuid::new_v4(), 5);
        let mut idle_copy = stored.clone();
        idle_copy.revision = 2;
        let tab = Uuid::new_v4();
        let verdict = judged(Some(&stored), &idle_copy, &guard(tab, &[], 1));
        let Verdict::Unchanged(next) = verdict else {
            panic!("content is unchanged");
        };
        assert_eq!((next.revision, next.revised_by), (5, stored.revised_by));
        assert_eq!(next.save_sequences.get(&tab), Some(&1));
    }

    #[test]
    fn test_unchanged_save_from_the_writer_advances_only_its_sequence() {
        let tab = Uuid::new_v4();
        let stored = stored_by(tab, 5);
        let verdict = judged(Some(&stored), &stored.clone(), &guard(tab, &[], 9));
        let Verdict::Unchanged(next) = verdict else {
            panic!("content is unchanged");
        };
        assert_eq!(
            (next.revision, next.revised_by, next.revised_seq),
            (5, Some(tab), 0)
        );
        assert_eq!(next.save_sequences.get(&tab), Some(&9));
    }

    #[test]
    fn test_saved_revision_maps_every_verdict_and_write_result() {
        let next = || {
            Verdict::Write(Box::new(stamped(
                None,
                &UserState::new(Uuid::new_v4()),
                &guard(Uuid::new_v4(), &[], 1),
            )))
        };
        assert_eq!(saved_revision(&Verdict::Refused, true), None);
        let unchanged = Verdict::Unchanged(Box::new(UserState {
            revision: 4,
            ..UserState::default()
        }));
        assert_eq!(saved_revision(&unchanged, false), None);
        assert_eq!(saved_revision(&unchanged, true), Some(4));
        assert_eq!(saved_revision(&next(), true), Some(1));
        assert_eq!(saved_revision(&next(), false), None);
    }

    #[tokio::test]
    async fn test_answered_is_saved_with_a_revision_and_stale_with_the_stored_copy() {
        let p = in_memory::InMemoryPersistence::new();
        let state = UserState::new(Uuid::new_v4());
        p.save(&state, &guard(Uuid::new_v4(), &[], 1))
            .await
            .unwrap();
        let saved = answered(&p, state.user_id, Some(1)).await.unwrap();
        assert_eq!(saved, SaveOutcome::Saved { revision: 1 });
        let refused = answered(&p, state.user_id, None).await.unwrap();
        assert!(matches!(refused, SaveOutcome::Stale(copy) if copy.user_id == state.user_id));
    }
    #[test]
    fn test_stored_copy_has_no_usage_stats() {
        let mut incoming = UserState::new(Uuid::new_v4());
        incoming
            .usage_stats
            .response_events
            .push(dialect_coach_shared::models::AgentUsage {
                timestamp: 1,
                input_tokens: 1,
                output_tokens: 1,
                is_retry: false,
                is_estimate: false,
                provider: "p".to_string(),
                model: "m".to_string(),
            });
        let next = written(judged(None, &incoming, &guard(Uuid::new_v4(), &[], 1)));
        assert_eq!(next.usage_stats.response_count(), 0);
    }
}

#[cfg(test)]
pub(crate) mod save_guard_checks {
    use super::*;
    use dialect_coach_shared::models::{
        AgentResponse, Dialect, Explained, Formality, Language, LanguagePlan, LearningGoal,
        LearningItem, LearningItemType, Message, MessageMetadata, PlanStep, StepType, TeachingMode,
    };
    use std::sync::Arc;
    use tokio::sync::Barrier;

    async fn concurrent_save(
        p: Arc<dyn UserPersistence>,
        state: UserState,
        guard: SaveGuard,
        gate: Arc<Barrier>,
    ) -> SaveOutcome {
        gate.wait().await;
        p.save(&state, &guard).await.unwrap()
    }

    pub(crate) async fn race(
        p: Arc<dyn UserPersistence>,
        left: (UserState, SaveGuard),
        right: (UserState, SaveGuard),
    ) -> (SaveOutcome, SaveOutcome) {
        let gate = Arc::new(Barrier::new(3));
        let a = tokio::spawn(concurrent_save(p.clone(), left.0, left.1, gate.clone()));
        let b = tokio::spawn(concurrent_save(p, right.0, right.1, gate.clone()));
        gate.wait().await;
        (a.await.unwrap(), b.await.unwrap())
    }

    pub(crate) fn assert_one_content_winner(a: &SaveOutcome, b: &SaveOutcome, after: &UserState) {
        assert_ne!(is_stale(a), is_stale(b));
        assert_eq!(after.revision, 2);
        let female = after.user_gender == dialect_coach_shared::UserGender::Female;
        assert_ne!(after.tts_enabled, female);
    }

    pub(crate) fn competing_states(base: UserState) -> (UserState, UserState) {
        let mut left = base.clone();
        left.tts_enabled = true;
        let mut right = base;
        right.user_gender = dialect_coach_shared::UserGender::Female;
        (left, right)
    }
    async fn saved_by(
        p: &dyn UserPersistence,
        state: &UserState,
        (tab, restores, seq): (Uuid, &[Uuid], u64),
    ) -> SaveOutcome {
        p.save(state, &guard(tab, restores, seq)).await.unwrap()
    }

    fn is_stale(outcome: &SaveOutcome) -> bool {
        matches!(outcome, SaveOutcome::Stale(_))
    }

    fn fresh() -> UserState {
        UserState::new(Uuid::new_v4())
    }

    async fn stored(p: &dyn UserPersistence, state: &UserState) -> UserState {
        p.load(state.user_id).await.unwrap().unwrap()
    }

    pub async fn first_save_is_revision_one(p: &dyn UserPersistence) {
        let (state, tab) = (fresh(), Uuid::new_v4());
        let outcome = saved_by(p, &state, (tab, &[], 1)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 1 });
        let loaded = stored(p, &state).await;
        assert_eq!((loaded.revision, loaded.revised_by), (1, Some(tab)));
        assert_eq!(loaded.revised_seq, 1);
    }

    pub async fn save_on_the_stored_revision_is_accepted(p: &dyn UserPersistence) {
        let state = fresh();
        saved_by(p, &state, (Uuid::new_v4(), &[], 1)).await;
        let mut loaded = stored(p, &state).await;
        loaded.tts_enabled = true;
        let outcome = saved_by(p, &loaded, (Uuid::new_v4(), &[], 1)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 2 });
    }

    pub async fn save_from_the_writing_tab_is_accepted(p: &dyn UserPersistence) {
        let (mut state, tab) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (tab, &[], 1)).await;
        state.tts_enabled = true;
        let outcome = saved_by(p, &state, (tab, &[], 2)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 2 });
    }

    pub async fn older_save_from_the_writing_tab_is_refused(p: &dyn UserPersistence) {
        let (mut state, tab) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (tab, &[], 2)).await;
        state.tts_enabled = true;
        assert!(is_stale(&saved_by(p, &state, (tab, &[], 1)).await));
        assert!(is_stale(&saved_by(p, &state, (tab, &[], 2)).await));
    }

    pub async fn stale_save_from_another_tab_is_refused(p: &dyn UserPersistence) {
        let mut state = fresh();
        state.tts_enabled = true;
        saved_by(p, &state, (Uuid::new_v4(), &[], 1)).await;
        let old = UserState::new(state.user_id);
        let outcome = saved_by(p, &old, (Uuid::new_v4(), &[], 1)).await;
        let SaveOutcome::Stale(copy) = outcome else {
            panic!("a save built on an older copy by another tab is refused");
        };
        assert!(copy.tts_enabled);
        assert_eq!(stored(p, &state).await, *copy);
    }

    pub async fn restored_copy_is_accepted_when_its_page_was_the_last_writer(
        p: &dyn UserPersistence,
    ) {
        let (mut state, page) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (page, &[], 9)).await;
        state.tts_enabled = true;
        let outcome = saved_by(p, &state, (Uuid::new_v4(), &[page], 1)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 2 });
    }

    pub async fn restored_copy_is_refused_when_another_tab_saved_since(p: &dyn UserPersistence) {
        let (mut state, page) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (page, &[], 1)).await;
        let mut loaded = stored(p, &state).await;
        loaded.tts_enabled = true;
        saved_by(p, &loaded, (Uuid::new_v4(), &[], 1)).await;
        state.user_gender = dialect_coach_shared::UserGender::Female;
        let outcome = saved_by(p, &state, (Uuid::new_v4(), &[page], 1)).await;
        assert!(is_stale(&outcome));
    }

    pub async fn old_page_id_is_retired_after_one_restored_save(p: &dyn UserPersistence) {
        let (mut state, page) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (page, &[], 1)).await;
        state.tts_enabled = true;
        saved_by(p, &state, (Uuid::new_v4(), &[page], 1)).await;
        state.tts_enabled = false;
        let outcome = saved_by(p, &state, (Uuid::new_v4(), &[page], 1)).await;
        assert!(is_stale(&outcome));
    }

    pub async fn restored_save_is_followed_by_a_pipelined_save(p: &dyn UserPersistence) {
        let (mut state, page, new_page) = (fresh(), Uuid::new_v4(), Uuid::new_v4());
        saved_by(p, &state, (page, &[], 1)).await;
        state.tts_enabled = true;
        saved_by(p, &state, (new_page, &[page], 1)).await;
        state.tts_enabled = false;
        let outcome = saved_by(p, &state, (new_page, &[], 2)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 3 });
    }

    pub async fn lost_restored_save_redone_is_accepted(p: &dyn UserPersistence) {
        let (mut state, page, new_page) = (fresh(), Uuid::new_v4(), Uuid::new_v4());
        saved_by(p, &state, (page, &[], 1)).await;
        state.tts_enabled = true;
        let first = saved_by(p, &state, (new_page, &[page], 1)).await;
        state.tts_enabled = false;
        let redone = saved_by(p, &state, (new_page, &[page], 2)).await;
        assert_eq!(first, SaveOutcome::Saved { revision: 2 });
        assert_eq!(redone, SaveOutcome::Saved { revision: 3 });
    }

    pub async fn restored_copy_naming_its_own_page_obeys_the_seq_rule(p: &dyn UserPersistence) {
        let (mut state, tab) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (tab, &[], 5)).await;
        state.tts_enabled = true;
        assert!(is_stale(&saved_by(p, &state, (tab, &[tab], 4)).await));
        let outcome = saved_by(p, &state, (tab, &[tab], 6)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 2 });
    }

    pub async fn double_reload_naming_both_pages_is_accepted(p: &dyn UserPersistence) {
        let (mut state, page, first) = (fresh(), Uuid::new_v4(), Uuid::new_v4());
        saved_by(p, &state, (page, &[], 1)).await;
        state.tts_enabled = true;
        saved_by(p, &state, (first, &[page, first], 1)).await;
        state.tts_enabled = false;
        let lineage = [page, first, Uuid::new_v4()];
        let outcome = saved_by(p, &state, (lineage[2], &lineage, 1)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 3 });
    }

    pub async fn list_naming_no_stored_writer_is_refused(p: &dyn UserPersistence) {
        let (mut state, lineage) = (fresh(), [Uuid::new_v4(), Uuid::new_v4()]);
        saved_by(p, &state, (Uuid::new_v4(), &[], 1)).await;
        state.tts_enabled = true;
        let outcome = saved_by(p, &state, (Uuid::new_v4(), &lineage, 1)).await;
        assert!(is_stale(&outcome));
    }

    pub async fn unchanged_save_records_order_without_changing_content(p: &dyn UserPersistence) {
        let (state, tab) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (tab, &[], 1)).await;
        let idle_copy = stored(p, &state).await;
        let idle = Uuid::new_v4();
        let outcome = saved_by(p, &idle_copy, (idle, &[], 1)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 1 });
        let after = stored(p, &state).await;
        assert_eq!((after.revision, after.revised_by), (1, Some(tab)));
        assert_eq!(after.save_sequences.get(&idle), Some(&1));
    }

    pub async fn reordered_unchanged_save_refuses_older_edit(p: &dyn UserPersistence) {
        let (mut state, tab) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (tab, &[], 1)).await;
        state = stored(p, &state).await;
        let mut older = state.clone();
        older.tts_enabled = true;
        assert_eq!(
            saved_by(p, &state, (tab, &[], 3)).await,
            SaveOutcome::Saved { revision: 1 }
        );
        assert!(is_stale(&saved_by(p, &older, (tab, &[], 2)).await));
        let after = stored(p, &state).await;
        assert_eq!(
            (after.tts_enabled, after.revision, after.revised_by),
            (false, 1, Some(tab))
        );
        assert_eq!(after.save_sequences.get(&tab), Some(&3));
    }

    pub async fn idle_page_older_edit_cannot_use_matching_base(p: &dyn UserPersistence) {
        let (state, writer, idle) = (fresh(), Uuid::new_v4(), Uuid::new_v4());
        saved_by(p, &state, (writer, &[], 1)).await;
        let off = stored(p, &state).await;
        let mut on = off.clone();
        on.tts_enabled = true;
        assert_eq!(
            saved_by(p, &off, (idle, &[], 3)).await,
            SaveOutcome::Saved { revision: 1 }
        );
        assert!(is_stale(&saved_by(p, &on, (idle, &[], 2)).await));
        let after = stored(p, &state).await;
        assert_eq!(
            (after.tts_enabled, after.revision, after.revised_by),
            (false, 1, Some(writer))
        );
        assert_eq!(after.save_sequences.get(&idle), Some(&3));
    }

    pub async fn concurrent_saves_keep_the_newest_page_sequence(p: Arc<dyn UserPersistence>) {
        let (state, tab) = (fresh(), Uuid::new_v4());
        saved_by(p.as_ref(), &state, (tab, &[], 1)).await;
        let off = stored(p.as_ref(), &state).await;
        let mut on = off.clone();
        on.tts_enabled = true;
        let (_, newer) = race(
            p.clone(),
            (on, guard(tab, &[], 2)),
            (off, guard(tab, &[], 3)),
        )
        .await;
        assert!(matches!(newer, SaveOutcome::Saved { .. }));
        let after = stored(p.as_ref(), &state).await;
        assert!(!after.tts_enabled);
        assert_eq!(after.save_sequences.get(&tab), Some(&3));
    }

    pub async fn concurrent_tabs_accept_only_one_content_write(p: Arc<dyn UserPersistence>) {
        let state = fresh();
        saved_by(p.as_ref(), &state, (Uuid::new_v4(), &[], 1)).await;
        let (left, right) = competing_states(stored(p.as_ref(), &state).await);
        let (a, b) = race(
            p.clone(),
            (left, guard(Uuid::new_v4(), &[], 1)),
            (right, guard(Uuid::new_v4(), &[], 1)),
        )
        .await;
        let after = stored(p.as_ref(), &state).await;
        assert_one_content_winner(&a, &b, &after);
    }

    pub async fn idle_tabs_unchanged_resave_does_not_refuse_the_next_edit(p: &dyn UserPersistence) {
        let (mut state, writer) = (fresh(), Uuid::new_v4());
        saved_by(p, &state, (writer, &[], 1)).await;
        let idle_copy = stored(p, &state).await;
        saved_by(p, &idle_copy, (Uuid::new_v4(), &[], 1)).await;
        state.tts_enabled = true;
        let outcome = saved_by(p, &state, (writer, &[], 2)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 2 });
    }

    fn reply(dialect: Dialect) -> Message {
        let metadata = MessageMetadata::at_now(
            Formality::Informal,
            TeachingMode::Immersive,
            Language::Spanish,
            dialect,
            Uuid::new_v4(),
        );
        Message::agent_message(AgentResponse::from("hola"), metadata, None)
    }

    fn review_plan(dialect: Dialect) -> LanguagePlan {
        let review = StepType::Review {
            review_step_ids: vec![],
        };
        let step = PlanStep::new(1, "Review".into(), review, "Review".into());
        LanguagePlan::new("Plan".into(), dialect, None, vec![step])
    }

    fn populated() -> UserState {
        let mut state = UserState::new(Uuid::new_v4());
        let dialect = state.active_branch_dialect();
        let explained = Explained::new("che".into(), "a Rioplatense interjection".into());
        let item = LearningItem::new(LearningItemType::Explanation(explained), dialect);
        let goal = LearningGoal {
            completed: Some(true),
            goal: "order coffee".into(),
            dialect,
        };
        Arc::make_mut(&mut state.conversation_history).push(reply(dialect));
        Arc::make_mut(&mut state.learning_items).push(item);
        Arc::make_mut(&mut state.learning_goals).push(goal);
        Arc::make_mut(&mut state.language_plans).push(review_plan(dialect));
        state
    }

    pub async fn populated_account_unchanged_resave_is_unchanged(p: &dyn UserPersistence) {
        let (state, tab) = (populated(), Uuid::new_v4());
        saved_by(p, &state, (tab, &[], 1)).await;
        let loaded = stored(p, &state).await;
        let outcome = saved_by(p, &loaded, (Uuid::new_v4(), &[], 1)).await;
        assert_eq!(outcome, SaveOutcome::Saved { revision: 1 });
        let after = stored(p, &state).await;
        assert_eq!((after.revision, after.revised_by), (1, Some(tab)));
    }
}
