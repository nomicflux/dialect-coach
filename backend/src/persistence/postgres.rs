use super::{UserPersistence, Verdict, answered, judged, saved_revision};
use anyhow::{Result, anyhow};
use dialect_coach_shared::{
    CURRENT_USER_STATE_VERSION, InviteCode, SaveGuard, SaveOutcome, UsageStats, User, UserState,
    UserStateVersion, VersionedData, migrate_user_state_to_current,
};
use serde_json::Value as JsonValue;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub struct PostgresPersistence {
    pool: sqlx::PgPool,
}

impl PostgresPersistence {
    pub fn new(pool: sqlx::PgPool) -> Self {
        Self { pool }
    }
}

fn serialize_to_json<T: serde::Serialize>(value: &T) -> Result<JsonValue> {
    Ok(serde_json::to_value(value)?)
}

fn deserialize_from_json<T: serde::de::DeserializeOwned>(value: &JsonValue) -> Result<T> {
    Ok(serde_json::from_value(value.clone())?)
}

fn serialize_versioned_user_state(state: &UserState) -> Result<JsonValue> {
    let wrapper = VersionedData {
        version: CURRENT_USER_STATE_VERSION,
        data: serde_json::to_value(state)?,
    };
    Ok(serde_json::to_value(wrapper)?)
}

fn deserialize_versioned_user_state(data: &JsonValue) -> Result<UserState> {
    let wrapper: VersionedData<UserStateVersion> = serde_json::from_value(data.clone())?;
    // Pass raw JSON to migration, deserialize after
    migrate_user_state_to_current(wrapper.version, wrapper.data)
        .map_err(|e| anyhow::anyhow!("Migration failed: {}", e))
}

async fn lock_stored(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Option<UserState>> {
    let row = sqlx::query("SELECT data FROM user_states WHERE user_id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
    row.map(|r| {
        let data: JsonValue = r.get("data");
        deserialize_versioned_user_state(&data)
    })
    .transpose()
}

fn version_label() -> Result<String> {
    let version = serde_json::to_value(CURRENT_USER_STATE_VERSION)?;
    let label = version.as_str();
    label
        .map(str::to_string)
        .ok_or_else(|| anyhow!("Invalid version serialization"))
}

const INSERT_STATE: &str = "INSERT INTO user_states (user_id, data, version) VALUES ($1, $2, $3)";
const KEEP_FIRST_SAVE: &str = " ON CONFLICT (user_id) DO NOTHING";
const REPLACE_STATE: &str =
    " ON CONFLICT (user_id) DO UPDATE SET data = $2, version = $3, updated_at = NOW()";

fn write_sql(first_save: bool) -> String {
    let conflict = if first_save {
        KEEP_FIRST_SAVE
    } else {
        REPLACE_STATE
    };
    format!("{INSERT_STATE}{conflict}")
}

async fn write_state(
    tx: &mut Transaction<'_, Postgres>,
    state: &UserState,
    first_save: bool,
) -> Result<bool> {
    let data = serialize_versioned_user_state(state)?;
    let written = sqlx::query(&write_sql(first_save))
        .bind(state.user_id)
        .bind(&data)
        .bind(version_label()?)
        .execute(&mut **tx)
        .await?;
    Ok(written.rows_affected() == 1)
}

async fn write_if_accepted(
    tx: &mut Transaction<'_, Postgres>,
    incoming: &UserState,
    guard: &SaveGuard,
) -> Result<Option<u64>> {
    let stored = lock_stored(tx, incoming.user_id).await?;
    let verdict = judged(stored.as_ref(), incoming, guard);
    let written = match &verdict {
        Verdict::Write(next) | Verdict::Unchanged(next) => {
            write_state(tx, next, stored.is_none()).await?
        }
        _ => false,
    };
    Ok(saved_revision(&verdict, written))
}

fn parse_user_from_row(r: &sqlx::postgres::PgRow) -> User {
    let id: Uuid = r.get("id");
    let username: String = r.get("username");
    let email: Option<String> = r.get("email");
    let is_admin: bool = r.try_get("is_admin").unwrap_or(false);
    User {
        id,
        username,
        email: email.unwrap_or_default(),
        is_admin,
    }
}

fn parse_invite_code_from_row(r: &sqlx::postgres::PgRow) -> InviteCode {
    let code: String = r.get("code");
    let created_date: i64 = r.get("created_date");
    let used_by: Option<Uuid> = r.get("used_by");
    let expiration: Option<i64> = r.get("expiration");
    let is_admin: bool = r.get("is_admin");
    InviteCode {
        code,
        created_date,
        used_by,
        expiration,
        is_admin,
    }
}

#[async_trait::async_trait]
impl UserPersistence for PostgresPersistence {
    async fn initialize(&self) -> Result<()> {
        sqlx::migrate!("./sql/migrations")
            .run(&self.pool)
            .await
            .map_err(|e| anyhow::anyhow!("Migration failed: {}", e))?;
        tracing::info!("PostgreSQL persistence initialized with migrations applied");
        Ok(())
    }

    async fn save(&self, user_state: &UserState, guard: &SaveGuard) -> Result<SaveOutcome> {
        let mut tx = self.pool.begin().await?;
        let saved = write_if_accepted(&mut tx, user_state, guard).await?;
        match saved {
            Some(_) => tx.commit().await?,
            None => tx.rollback().await?,
        }
        tracing::debug!(
            "Answered a user state save on postgres: {}",
            user_state.user_id
        );
        answered(self, user_state.user_id, saved).await
    }

    async fn load(&self, user_id: Uuid) -> Result<Option<UserState>> {
        let row = sqlx::query("SELECT data FROM user_states WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?;

        let mut result = match row {
            Some(r) => {
                let data: JsonValue = r.get("data");
                Some(deserialize_versioned_user_state(&data)?)
            }
            None => None,
        };

        if let Some(ref mut state) = result
            && let Some(stats) = self.load_usage_stats(user_id).await?
        {
            state.usage_stats = stats;
        }

        tracing::debug!(
            "Loaded user state from postgres: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn create_user(&self, user: &User, password_hash: String) -> Result<()> {
        if user.username.trim().is_empty() {
            return Err(anyhow!("Username cannot be empty"));
        }

        let result = sqlx::query(
            "INSERT INTO users (id, username, email, password_hash, is_admin) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(user.id)
        .bind(&user.username)
        .bind(&user.email)
        .bind(&password_hash)
        .bind(user.is_admin)
        .execute(&self.pool)
        .await;

        match result {
            Ok(_) => {
                tracing::debug!("Created user: {}", user.username);
                Ok(())
            }
            Err(e) => {
                let msg = if e.to_string().contains("unique constraint") {
                    "Username already exists"
                } else {
                    "Failed to create user"
                };
                Err(anyhow!(msg))
            }
        }
    }

    async fn load_user_by_username(&self, username: &str) -> Result<Option<(User, String)>> {
        let row = sqlx::query(
            "SELECT id, username, email, password_hash, is_admin FROM users WHERE username = $1",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await?;

        let result = row.map(|r| {
            let user = parse_user_from_row(&r);
            let password_hash: String = r.get("password_hash");
            (user, password_hash)
        });

        tracing::debug!(
            "Loaded user by username: {} (found: {})",
            username,
            result.is_some()
        );
        Ok(result)
    }

    async fn load_user_by_id(&self, user_id: Uuid) -> Result<Option<User>> {
        let row = sqlx::query("SELECT id, username, email, is_admin FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?;

        let result = row.map(|r| parse_user_from_row(&r));

        tracing::debug!(
            "Loaded user by ID: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn save_usage_stats(&self, user_id: Uuid, usage_stats: &UsageStats) -> Result<()> {
        let data = serialize_to_json(usage_stats)?;

        sqlx::query(
            "INSERT INTO usage_stats (user_id, data) VALUES ($1, $2)
             ON CONFLICT (user_id) DO UPDATE SET data = $2, updated_at = NOW()",
        )
        .bind(user_id)
        .bind(&data)
        .execute(&self.pool)
        .await?;

        tracing::debug!("Saved usage stats to postgres: {}", user_id);
        Ok(())
    }

    async fn load_usage_stats(&self, user_id: Uuid) -> Result<Option<UsageStats>> {
        let row = sqlx::query("SELECT data FROM usage_stats WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?;

        let result = row
            .map(|r| {
                let data: JsonValue = r.get("data");
                deserialize_from_json(&data)
            })
            .transpose()?;

        tracing::debug!(
            "Loaded usage stats from postgres: {} (found: {})",
            user_id,
            result.is_some()
        );
        Ok(result)
    }

    async fn create_invite_code(&self, invite_code: &InviteCode) -> Result<()> {
        sqlx::query(
            "INSERT INTO invite_codes (code, created_date, used_by, expiration, is_admin) VALUES ($1, $2, $3, $4, $5)"
        )
        .bind(&invite_code.code)
        .bind(invite_code.created_date)
        .bind(invite_code.used_by)
        .bind(invite_code.expiration)
        .bind(invite_code.is_admin)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn load_invite_code(&self, code: &str) -> Result<Option<InviteCode>> {
        tracing::info!("Loading invite code: '{}'", code);

        let row = sqlx::query(
            "SELECT code, created_date, used_by, expiration, is_admin FROM invite_codes WHERE code = $1",
        )
        .bind(code)
        .fetch_optional(&self.pool)
        .await?;

        let result = row.map(|r| parse_invite_code_from_row(&r));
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
        sqlx::query(
            "INSERT INTO invite_codes (code, created_date, used_by, expiration, is_admin) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (code) DO UPDATE SET used_by = $3, expiration = $4, is_admin = $5"
        )
        .bind(&invite_code.code)
        .bind(invite_code.created_date)
        .bind(invite_code.used_by)
        .bind(invite_code.expiration)
        .bind(invite_code.is_admin)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn list_invite_codes(&self) -> Result<Vec<InviteCode>> {
        let rows = sqlx::query(
            "SELECT code, created_date, used_by, expiration, is_admin FROM invite_codes",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| parse_invite_code_from_row(&r))
            .collect())
    }

    async fn delete_invite_code(&self, code: &str) -> Result<()> {
        sqlx::query("DELETE FROM invite_codes WHERE code = $1")
            .bind(code)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_label_is_the_current_version_name() {
        assert_eq!(version_label().unwrap(), "V9SaveRevision");
    }

    #[test]
    fn test_versioned_state_round_trips_with_its_revision() {
        let mut state = UserState::new(Uuid::new_v4());
        state.revision = 7;
        state.revised_by = Some(Uuid::new_v4());
        let data = serialize_versioned_user_state(&state).unwrap();
        assert_eq!(deserialize_versioned_user_state(&data).unwrap(), state);
    }

    #[test]
    fn test_first_save_keeps_the_row_a_racing_first_save_inserted() {
        let sql = write_sql(true);
        assert!(sql.ends_with("ON CONFLICT (user_id) DO NOTHING"));
        assert!(!sql.contains("DO UPDATE"));
    }

    #[test]
    fn test_later_save_replaces_the_locked_row() {
        let sql = write_sql(false);
        assert!(sql.starts_with("INSERT INTO user_states"));
        assert!(sql.contains("ON CONFLICT (user_id) DO UPDATE SET data = $2"));
    }
}
