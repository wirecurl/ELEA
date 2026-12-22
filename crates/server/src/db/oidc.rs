use elea_protocol::{OidcIdentity, OidcProvider, OidcProviderName};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::{time, unsigned, uuid};

/// A provider as sign-ins use it.
#[derive(Clone, PartialEq, Eq)]
pub struct Provider {
    pub id: Uuid,
    pub name: String,
    pub issuer: String,
    pub client_id: String,
    /// Sealed with the server's secret key, the provider id as context.
    pub client_secret: Vec<u8>,
    pub enabled: bool,
}

impl std::fmt::Debug for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Provider")
            .field("id", &self.id)
            .field("issuer", &self.issuer)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

pub fn insert(conn: &Connection, provider: &Provider, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO oidc_providers (id, name, issuer, client_id, client_secret, enabled, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        (
            provider.id.to_string(),
            &provider.name,
            &provider.issuer,
            &provider.client_id,
            &provider.client_secret,
            provider.enabled,
            now,
        ),
    )?;
    Ok(())
}

/// Stores the changeable fields of `provider`; false when it does not exist.
pub fn update(conn: &Connection, provider: &Provider, now: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE oidc_providers SET name = ?1, client_id = ?2, client_secret = ?3, enabled = ?4, updated_at = ?5 \
         WHERE id = ?6",
        (&provider.name, &provider.client_id, &provider.client_secret, provider.enabled, now, provider.id.to_string()),
    )?;
    Ok(changed > 0)
}

/// Deletes the provider with the identities linked to it; false when it does not exist.
pub fn delete(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    conn.execute("DELETE FROM oidc_identities WHERE provider_id = ?1", [id.to_string()])?;
    Ok(conn.execute("DELETE FROM oidc_providers WHERE id = ?1", [id.to_string()])? > 0)
}

const PROVIDER_COLUMNS: &str = "id, name, issuer, client_id, client_secret, enabled";

fn provider(row: &Row<'_>) -> rusqlite::Result<Provider> {
    Ok(Provider {
        id: uuid(row, 0)?,
        name: row.get(1)?,
        issuer: row.get(2)?,
        client_id: row.get(3)?,
        client_secret: row.get(4)?,
        enabled: row.get(5)?,
    })
}

pub fn get(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<Provider>> {
    conn.query_row(&format!("SELECT {PROVIDER_COLUMNS} FROM oidc_providers WHERE id = ?1"), [id.to_string()], provider)
        .optional()
}

/// Every provider, oldest first.
pub fn all(conn: &Connection) -> rusqlite::Result<Vec<Provider>> {
    let mut statement = conn.prepare(&format!("SELECT {PROVIDER_COLUMNS} FROM oidc_providers ORDER BY id"))?;
    statement.query_map([], provider)?.collect()
}

pub fn issuer_taken(conn: &Connection, issuer: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM oidc_providers WHERE issuer = ?1)", [issuer], |row| row.get(0))
}

const SUMMARY: &str = "SELECT p.id, p.name, p.issuer, p.client_id, p.enabled, p.created_at, \
                       (SELECT count(*) FROM oidc_identities i WHERE i.provider_id = p.id) FROM oidc_providers p";

fn summary_row(row: &Row<'_>) -> rusqlite::Result<OidcProvider> {
    Ok(OidcProvider {
        id: uuid(row, 0)?,
        name: row.get(1)?,
        issuer: row.get(2)?,
        client_id: row.get(3)?,
        enabled: row.get(4)?,
        created_at: time(row, 5)?,
        linked_users: unsigned(6, row.get(6)?)?,
    })
}

/// Every provider as admins see it, oldest first.
pub fn summaries(conn: &Connection) -> rusqlite::Result<Vec<OidcProvider>> {
    let mut statement = conn.prepare(&format!("{SUMMARY} ORDER BY p.id"))?;
    statement.query_map([], summary_row)?.collect()
}

pub fn summary(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<OidcProvider>> {
    conn.query_row(&format!("{SUMMARY} WHERE p.id = ?1"), [id.to_string()], summary_row).optional()
}

/// The providers people can sign in with, by name.
pub fn enabled(conn: &Connection) -> rusqlite::Result<Vec<OidcProviderName>> {
    let mut statement =
        conn.prepare("SELECT id, name FROM oidc_providers WHERE enabled = 1 ORDER BY name COLLATE NOCASE, id")?;
    statement.query_map([], |row| Ok(OidcProviderName { id: uuid(row, 0)?, name: row.get(1)? }))?.collect()
}

/// How many accounts would have no way left to sign in without the provider: those with neither a password nor an
/// identity at another enabled provider.
pub fn sole_method_of(conn: &Connection, provider: Uuid) -> rusqlite::Result<u64> {
    let count = conn.query_row(
        "SELECT count(*) FROM oidc_identities i JOIN users u ON u.id = i.user_id \
         WHERE i.provider_id = ?1 AND u.password_hash IS NULL AND NOT EXISTS ( \
           SELECT 1 FROM oidc_identities o JOIN oidc_providers p ON p.id = o.provider_id \
           WHERE o.user_id = i.user_id AND o.provider_id != ?1 AND p.enabled = 1)",
        [provider.to_string()],
        |row| row.get(0),
    )?;
    unsigned(0, count)
}

/// The user an identity signs in as, and whether that user is disabled.
pub fn user_of(conn: &Connection, provider: Uuid, subject: &str) -> rusqlite::Result<Option<(Uuid, bool)>> {
    conn.query_row(
        "SELECT u.id, u.disabled_at IS NOT NULL FROM oidc_identities i JOIN users u ON u.id = i.user_id \
         WHERE i.provider_id = ?1 AND i.subject = ?2",
        (provider.to_string(), subject),
        |row| Ok((uuid(row, 0)?, row.get(1)?)),
    )
    .optional()
}

/// Whether `user` has an identity at `provider`.
pub fn is_linked(conn: &Connection, user: Uuid, provider: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM oidc_identities WHERE user_id = ?1 AND provider_id = ?2)",
        (user.to_string(), provider.to_string()),
        |row| row.get(0),
    )
}

/// Links an identity that is linked to no one, to a user who has none at the provider yet.
pub fn link(conn: &Connection, provider: Uuid, subject: &str, user: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO oidc_identities (provider_id, subject, user_id, created_at) VALUES (?1, ?2, ?3, ?4)",
        (provider.to_string(), subject, user.to_string(), now),
    )?;
    Ok(())
}

/// Removes the identity of `user` at `provider`; false when there is none.
pub fn unlink(conn: &Connection, user: Uuid, provider: Uuid) -> rusqlite::Result<bool> {
    let removed = conn.execute(
        "DELETE FROM oidc_identities WHERE user_id = ?1 AND provider_id = ?2",
        (user.to_string(), provider.to_string()),
    )?;
    Ok(removed > 0)
}

/// The identities of `user`, by provider name.
pub fn identities(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<OidcIdentity>> {
    let mut statement = conn.prepare(
        "SELECT p.id, p.name, i.created_at FROM oidc_identities i JOIN oidc_providers p ON p.id = i.provider_id \
         WHERE i.user_id = ?1 ORDER BY p.name COLLATE NOCASE, p.id",
    )?;
    statement
        .query_map([user.to_string()], |row| {
            Ok(OidcIdentity { provider_id: uuid(row, 0)?, provider_name: row.get(1)?, linked_at: time(row, 2)? })
        })?
        .collect()
}

/// How many identities of `user` at enabled providers other than `except` there are.
pub fn other_identities(conn: &Connection, user: Uuid, except: Uuid) -> rusqlite::Result<u64> {
    let count = conn.query_row(
        "SELECT count(*) FROM oidc_identities i JOIN oidc_providers p ON p.id = i.provider_id \
         WHERE i.user_id = ?1 AND i.provider_id != ?2 AND p.enabled = 1",
        (user.to_string(), except.to_string()),
        |row| row.get(0),
    )?;
    unsigned(0, count)
}
