//! Persistance SQLite : profils, comptes, file des messages et historique.
//!
//! Règle d'idempotence (le but de la conception en deux étapes) : l'étape de transport et l'étape de copie ont des statuts distincts
//! et des requêtes de prise en charge distinctes. `claim_copy` ne choisit que des messages dont le transport est déjà `sent`, et aucune
//! méthode de l'étape de copie ne touche à `transport_status` : un échec de copie ne peut donc jamais provoquer un nouvel envoi.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::model::*;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("base de données : {0}")]
    Db(#[from] rusqlite::Error),
    #[error("données invalides : {0}")]
    Invalid(String),
    #[error("not found")]
    NotFound,
}
pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    conn: Mutex<Connection>,
}

const SCHEMA_VERSION: i64 = 3;

const MESSAGE_COLUMNS: &str = "id, profile_id, received_at, mail_from, recipients, subject, header_from, message_id, size, attachments, \
     transport_status, transport_attempts, transport_next_at, transport_error, provider_message_id, sent_at, \
     copy_status, copy_attempts, copy_next_at, copy_error, copied_at, provider_status";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(
                "CREATE TABLE profiles (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    smtp_login TEXT NOT NULL UNIQUE COLLATE NOCASE,
                    data TEXT NOT NULL
                );
                CREATE TABLE accounts (
                    id TEXT PRIMARY KEY,
                    kind TEXT NOT NULL,
                    label TEXT NOT NULL,
                    data TEXT NOT NULL
                );
                CREATE TABLE messages (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    profile_id TEXT NOT NULL,
                    received_at INTEGER NOT NULL,
                    mail_from TEXT NOT NULL,
                    recipients TEXT NOT NULL,
                    subject TEXT NOT NULL,
                    header_from TEXT NOT NULL,
                    message_id TEXT NOT NULL,
                    size INTEGER NOT NULL,
                    attachments INTEGER NOT NULL,
                    raw BLOB,
                    transport_status TEXT NOT NULL,
                    transport_attempts INTEGER NOT NULL DEFAULT 0,
                    transport_next_at INTEGER NOT NULL DEFAULT 0,
                    transport_error TEXT,
                    provider_message_id TEXT,
                    sent_at INTEGER,
                    copy_status TEXT NOT NULL,
                    copy_attempts INTEGER NOT NULL DEFAULT 0,
                    copy_next_at INTEGER NOT NULL DEFAULT 0,
                    copy_error TEXT,
                    copied_at INTEGER,
                    provider_status TEXT
                );
                CREATE INDEX messages_transport ON messages(transport_status, transport_next_at);
                CREATE INDEX messages_copy ON messages(copy_status, copy_next_at);
                CREATE INDEX messages_received ON messages(received_at DESC);",
            )?;
        }
        if version < 2 {
            conn.execute_batch("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
        }
        if version < 3 {
            // `notified` : l'utilisateur a été prévenu (notification Windows) de cet échec.
            conn.execute_batch("ALTER TABLE messages ADD COLUMN notified INTEGER NOT NULL DEFAULT 0;")?;
        }
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ------------------------------------------------------------------ profils

    pub fn upsert_profile(&self, p: &Profile) -> Result<()> {
        let data = serde_json::to_string(p).map_err(|e| StoreError::Invalid(e.to_string()))?;
        self.conn().execute(
            "INSERT INTO profiles (id, name, smtp_login, data) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET name = ?2, smtp_login = ?3, data = ?4",
            params![p.id, p.name, p.smtp_login, data],
        )?;
        Ok(())
    }

    fn profile_from_row(row: &Row<'_>) -> rusqlite::Result<Profile> {
        let data: String = row.get(0)?;
        serde_json::from_str(&data).map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
    }

    pub fn get_profile(&self, id: &str) -> Result<Option<Profile>> {
        Ok(self.conn().query_row("SELECT data FROM profiles WHERE id = ?1", [id], Self::profile_from_row).optional()?)
    }

    pub fn profile_by_login(&self, login: &str) -> Result<Option<Profile>> {
        Ok(self.conn().query_row("SELECT data FROM profiles WHERE smtp_login = ?1", [login], Self::profile_from_row).optional()?)
    }

    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT data FROM profiles ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], Self::profile_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn delete_profile(&self, id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM profiles WHERE id = ?1", [id])?;
        Ok(())
    }

    // ------------------------------------------------------------------ comptes

    pub fn upsert_account(&self, a: &Account) -> Result<()> {
        let data = serde_json::to_string(&a.data).map_err(|e| StoreError::Invalid(e.to_string()))?;
        self.conn().execute(
            "INSERT INTO accounts (id, kind, label, data) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET kind = ?2, label = ?3, data = ?4",
            params![a.id, a.kind, a.label, data],
        )?;
        Ok(())
    }

    fn account_from_row(row: &Row<'_>) -> rusqlite::Result<Account> {
        let data: String = row.get(3)?;
        Ok(Account {
            id: row.get(0)?,
            kind: row.get(1)?,
            label: row.get(2)?,
            data: serde_json::from_str(&data).unwrap_or(serde_json::Value::Null),
        })
    }

    pub fn get_account(&self, id: &str) -> Result<Option<Account>> {
        Ok(self.conn().query_row("SELECT id, kind, label, data FROM accounts WHERE id = ?1", [id], Self::account_from_row).optional()?)
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, kind, label, data FROM accounts ORDER BY label COLLATE NOCASE")?;
        let rows = stmt.query_map([], Self::account_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn delete_account(&self, id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        Ok(())
    }

    // ------------------------------------------------------------------ réglages

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn().query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![key, value])?;
        Ok(())
    }

    // ------------------------------------------------------------------ messages

    pub fn insert_message(&self, m: &NewMessage, now: i64) -> Result<i64> {
        let copy_status = if m.copy_required { CopyStatus::Pending } else { CopyStatus::NotRequired };
        let conn = self.conn();
        conn.execute(
            "INSERT INTO messages (profile_id, received_at, mail_from, recipients, subject, header_from, message_id, size,
                                   attachments, raw, transport_status, transport_next_at, copy_status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'queued', ?2, ?11)",
            params![
                m.profile_id,
                now,
                m.mail_from,
                serde_json::to_string(&m.recipients).unwrap_or_else(|_| "[]".into()),
                m.subject,
                m.header_from,
                m.message_id,
                m.raw.len() as i64,
                m.attachments,
                m.raw,
                copy_status.as_str(),
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    fn message_from_row(row: &Row<'_>) -> rusqlite::Result<MessageRecord> {
        let recipients: String = row.get(4)?;
        let ts: String = row.get(10)?;
        let cs: String = row.get(16)?;
        Ok(MessageRecord {
            id: row.get(0)?,
            profile_id: row.get(1)?,
            received_at: row.get(2)?,
            mail_from: row.get(3)?,
            recipients: serde_json::from_str(&recipients).unwrap_or_default(),
            subject: row.get(5)?,
            header_from: row.get(6)?,
            message_id: row.get(7)?,
            size: row.get(8)?,
            attachments: row.get(9)?,
            transport_status: TransportStatus::parse(&ts).unwrap_or(TransportStatus::Failed),
            transport_attempts: row.get(11)?,
            transport_next_at: row.get(12)?,
            transport_error: row.get(13)?,
            provider_message_id: row.get(14)?,
            sent_at: row.get(15)?,
            copy_status: CopyStatus::parse(&cs).unwrap_or(CopyStatus::Failed),
            copy_attempts: row.get(17)?,
            copy_next_at: row.get(18)?,
            copy_error: row.get(19)?,
            copied_at: row.get(20)?,
            provider_status: row.get(21)?,
        })
    }

    pub fn get_message(&self, id: i64) -> Result<Option<MessageRecord>> {
        let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ?1");
        Ok(self.conn().query_row(&sql, [id], Self::message_from_row).optional()?)
    }

    pub fn raw_message(&self, id: i64) -> Result<Option<Vec<u8>>> {
        let raw: Option<Option<Vec<u8>>> = self.conn().query_row("SELECT raw FROM messages WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        Ok(raw.flatten())
    }

    /// Historique, du plus récent au plus ancien. `profile_id` et `text` (sous-chaîne de l'objet / du destinataire / de l'expéditeur) sont des filtres facultatifs.
    pub fn list_messages(&self, profile_id: Option<&str>, text: Option<&str>, limit: i64) -> Result<Vec<MessageRecord>> {
        let like = text.filter(|t| !t.is_empty()).map(|t| format!("%{}%", t.replace('%', "\\%").replace('_', "\\_")));
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages
             WHERE (?1 IS NULL OR profile_id = ?1)
               AND (?2 IS NULL OR subject LIKE ?2 ESCAPE '\\' OR recipients LIKE ?2 ESCAPE '\\' OR header_from LIKE ?2 ESCAPE '\\')
             ORDER BY received_at DESC, id DESC LIMIT ?3"
        );
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![profile_id, like, limit], Self::message_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    // ---- étape 1 : transport

    /// Prend de façon atomique le plus ancien message `queued` arrivé à échéance et le marque `sending`.
    pub fn claim_transport(&self, now: i64) -> Result<Option<MessageRecord>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE transport_status = 'queued' AND transport_next_at <= ?1 ORDER BY id LIMIT 1");
        let msg = tx.query_row(&sql, [now], Self::message_from_row).optional()?;
        if let Some(m) = &msg {
            tx.execute("UPDATE messages SET transport_status = 'sending', transport_attempts = transport_attempts + 1 WHERE id = ?1", [m.id])?;
        }
        tx.commit()?;
        Ok(msg.map(|mut m| {
            m.transport_status = TransportStatus::Sending;
            m.transport_attempts += 1;
            m
        }))
    }

    /// Heures de distribution (secondes Unix, croissantes) des messages qu'un profil a distribués depuis `since`.
    pub fn sent_times_since(&self, profile_id: &str, since: i64) -> Result<Vec<i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT sent_at FROM messages WHERE profile_id = ?1 AND transport_status = 'sent' AND sent_at >= ?2 ORDER BY sent_at")?;
        let rows = stmt.query_map(params![profile_id, since], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Remet un message pris en charge dans la file jusqu'à `until` **sans compter de tentative** (la distribution n'a pas été essayée).
    pub fn defer_transport(&self, id: i64, until: i64, reason: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE messages SET transport_status = 'queued', transport_attempts = MAX(transport_attempts - 1, 0), transport_next_at = ?2, transport_error = ?3 WHERE id = ?1",
            params![id, until, reason],
        )?;
        Ok(())
    }

    pub fn transport_succeeded(&self, id: i64, provider_message_id: Option<&str>, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE messages SET transport_status = 'sent', transport_error = NULL, provider_message_id = ?2, sent_at = ?3,
                    copy_next_at = CASE WHEN copy_status = 'pending' THEN ?3 ELSE copy_next_at END
             WHERE id = ?1",
            params![id, provider_message_id, now],
        )?;
        Ok(())
    }

    /// Enregistre un échec de transport. `retry_at = Some(t)` remet en file pour l'instant `t` ; `None` le marque définitivement en échec.
    pub fn transport_failed(&self, id: i64, error: &str, retry_at: Option<i64>) -> Result<()> {
        match retry_at {
            Some(t) => self.conn().execute(
                "UPDATE messages SET transport_status = 'queued', transport_error = ?2, transport_next_at = ?3 WHERE id = ?1",
                params![id, error, t],
            )?,
            None => self.conn().execute("UPDATE messages SET transport_status = 'failed', transport_error = ?2 WHERE id = ?1", params![id, error])?,
        };
        Ok(())
    }

    // ---- étape 2 : copie dans les Éléments envoyés (ne touche jamais aux colonnes du transport)

    /// Prend de façon atomique un message à échéance dont le transport est `sent` et dont la copie est `pending`.
    pub fn claim_copy(&self, now: i64) -> Result<Option<MessageRecord>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages WHERE transport_status = 'sent' AND copy_status = 'pending' AND copy_next_at <= ?1 ORDER BY id LIMIT 1"
        );
        let msg = tx.query_row(&sql, [now], Self::message_from_row).optional()?;
        if let Some(m) = &msg {
            tx.execute("UPDATE messages SET copy_status = 'copying', copy_attempts = copy_attempts + 1 WHERE id = ?1", [m.id])?;
        }
        tx.commit()?;
        Ok(msg.map(|mut m| {
            m.copy_status = CopyStatus::Copying;
            m.copy_attempts += 1;
            m
        }))
    }

    pub fn copy_succeeded(&self, id: i64, now: i64) -> Result<()> {
        self.conn().execute("UPDATE messages SET copy_status = 'done', copy_error = NULL, copied_at = ?2 WHERE id = ?1", params![id, now])?;
        Ok(())
    }

    pub fn copy_failed(&self, id: i64, error: &str, retry_at: Option<i64>) -> Result<()> {
        match retry_at {
            Some(t) => self.conn().execute("UPDATE messages SET copy_status = 'pending', copy_error = ?2, copy_next_at = ?3 WHERE id = ?1", params![id, error, t])?,
            None => self.conn().execute("UPDATE messages SET copy_status = 'failed', copy_error = ?2 WHERE id = ?1", params![id, error])?,
        };
        Ok(())
    }

    // ---- actions manuelles

    /// « Renvoyer au destinataire » : seulement pour un message en échec. Un message déjà `sent` n'est jamais renvoyé en silence :
    /// passer `force = true` pour l'action explicite de l'utilisateur sur un message distribué.
    pub fn resend_transport(&self, id: i64, now: i64, force: bool) -> Result<()> {
        let n = self.conn().execute(
            "UPDATE messages SET transport_status = 'queued', transport_attempts = 0, transport_error = NULL, transport_next_at = ?2,
                    sent_at = NULL, provider_message_id = NULL, provider_status = NULL, notified = 0
             WHERE id = ?1 AND (transport_status = 'failed' OR (?3 AND transport_status = 'sent'))",
            params![id, now, force],
        )?;
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }

    /// « Refaire seulement la copie » : exige un message envoyé avec une copie configurée ; ne touche jamais au transport.
    pub fn redo_copy(&self, id: i64, now: i64) -> Result<()> {
        let n = self.conn().execute(
            "UPDATE messages SET copy_status = 'pending', copy_attempts = 0, copy_error = NULL, copy_next_at = ?2, copied_at = NULL, notified = 0
             WHERE id = ?1 AND transport_status = 'sent' AND copy_status IN ('failed', 'done', 'pending')",
            params![id, now],
        )?;
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }

    /// Messages en échec (distribution abandonnée, ou copie abandonnée après une distribution réussie) dont l'utilisateur n'a pas encore
    /// été prévenu. Ils sont marqués comme notifiés.
    pub fn take_unnotified_failures(&self) -> Result<Vec<MessageRecord>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE notified = 0 AND (transport_status = 'failed' OR (transport_status = 'sent' AND copy_status = 'failed')) ORDER BY id");
        let rows = {
            let mut stmt = tx.prepare(&sql)?;
            let rows = stmt.query_map([], Self::message_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for m in &rows {
            tx.execute("UPDATE messages SET notified = 1 WHERE id = ?1", [m.id])?;
        }
        tx.commit()?;
        Ok(rows)
    }

    /// Messages distribués depuis `since` (secondes Unix) qui portent un identifiant de message du fournisseur : candidats à une recherche de statut.
    pub fn list_sent_since(&self, since: i64) -> Result<Vec<MessageRecord>> {
        let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE transport_status = 'sent' AND provider_message_id IS NOT NULL AND sent_at >= ?1 ORDER BY id DESC LIMIT 500");
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([since], Self::message_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn set_provider_status(&self, id: i64, status: &str) -> Result<()> {
        self.conn().execute("UPDATE messages SET provider_status = ?2 WHERE id = ?1", params![id, status])?;
        Ok(())
    }

    /// Reprise après plantage au démarrage : tout ce qui est resté `sending` / `copying` retourne dans la file.
    /// Un message interrompu en cours d'envoi peut, au pire, être envoyé deux fois (au moins une fois), ce qui est le côté sûr.
    pub fn recover_interrupted(&self) -> Result<()> {
        let conn = self.conn();
        conn.execute("UPDATE messages SET transport_status = 'queued' WHERE transport_status = 'sending'", [])?;
        conn.execute("UPDATE messages SET copy_status = 'pending' WHERE copy_status = 'copying'", [])?;
        Ok(())
    }

    /// Supprime le MIME brut des messages plus anciens que `before` (l'historique garde les métadonnées).
    pub fn purge_raw(&self, before: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE messages SET raw = NULL WHERE raw IS NOT NULL AND received_at < ?1
               AND transport_status IN ('sent', 'failed') AND copy_status IN ('not_required', 'done', 'failed')",
            [before],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(login: &str) -> Profile {
        Profile {
            id: format!("p-{login}"),
            name: format!("Profile {login}"),
            smtp_login: login.into(),
            transport: TransportConfig::Smtp { host: "smtp.example.test".into(), port: 587, security: SmtpSecurity::StartTls, username: "u".into(), secret_ref: "r".into() },
            sender_email: "sender@example.test".into(),
            sender_name: None,
            force_sender: false,
            bcc: vec![],
            daily_limit: None,
            copy: None,
            enabled: true,
        }
    }

    fn new_msg(copy: bool) -> NewMessage {
        NewMessage {
            profile_id: "p-a".into(),
            mail_from: "sender@example.test".into(),
            recipients: vec!["rcpt@example.test".into()],
            subject: "Invoice 42".into(),
            header_from: "sender@example.test".into(),
            message_id: "<id@example.test>".into(),
            attachments: 1,
            raw: b"Subject: Invoice 42\r\n\r\nbody".to_vec(),
            copy_required: copy,
        }
    }

    #[test]
    fn profiles_roundtrip_and_login_is_case_insensitive() {
        let s = Store::open_in_memory().unwrap();
        s.upsert_profile(&profile("Contact@Example.Test")).unwrap();
        assert!(s.profile_by_login("contact@example.test").unwrap().is_some());
        assert_eq!(s.list_profiles().unwrap().len(), 1);
        // Un second profil avec le même identifiant (casse différente) doit être refusé.
        let mut dup = profile("contact@example.test");
        dup.id = "other".into();
        assert!(s.upsert_profile(&dup).is_err());
        s.delete_profile("p-Contact@Example.Test").unwrap();
        assert!(s.list_profiles().unwrap().is_empty());
    }

    #[test]
    fn transport_claim_and_retry() {
        let s = Store::open_in_memory().unwrap();
        let id = s.insert_message(&new_msg(false), 100).unwrap();
        assert!(s.claim_transport(99).unwrap().is_none(), "not due yet");
        let m = s.claim_transport(100).unwrap().unwrap();
        assert_eq!((m.id, m.transport_attempts), (id, 1));
        assert!(s.claim_transport(100).unwrap().is_none(), "already claimed");
        s.transport_failed(id, "boom", Some(200)).unwrap();
        assert!(s.claim_transport(150).unwrap().is_none());
        let m = s.claim_transport(200).unwrap().unwrap();
        assert_eq!(m.transport_attempts, 2);
        s.transport_failed(id, "boom again", None).unwrap();
        assert_eq!(s.get_message(id).unwrap().unwrap().transport_status, TransportStatus::Failed);
    }

    #[test]
    fn copy_failure_never_requeues_the_transport() {
        let s = Store::open_in_memory().unwrap();
        let id = s.insert_message(&new_msg(true), 100).unwrap();
        assert!(s.claim_copy(1000).unwrap().is_none(), "copy must wait for the transport");
        s.claim_transport(100).unwrap().unwrap();
        s.transport_succeeded(id, Some("prov-1"), 110).unwrap();

        let c = s.claim_copy(110).unwrap().unwrap();
        assert_eq!(c.copy_attempts, 1);
        s.copy_failed(id, "graph 403", Some(500)).unwrap();
        s.copy_failed(id, "graph 403", None).unwrap();

        let m = s.get_message(id).unwrap().unwrap();
        assert_eq!(m.transport_status, TransportStatus::Sent, "transport state untouched by copy failure");
        assert_eq!(m.copy_status, CopyStatus::Failed);
        assert!(s.claim_transport(i64::MAX).unwrap().is_none(), "nothing may be re-sent");

        // Refaire seulement la copie.
        s.redo_copy(id, 600).unwrap();
        let m = s.get_message(id).unwrap().unwrap();
        assert_eq!((m.transport_status, m.copy_status), (TransportStatus::Sent, CopyStatus::Pending));
        assert!(s.claim_transport(i64::MAX).unwrap().is_none());
        assert!(s.claim_copy(600).unwrap().is_some());
        s.copy_succeeded(id, 610).unwrap();
        assert_eq!(s.get_message(id).unwrap().unwrap().copy_status, CopyStatus::Done);
    }

    #[test]
    fn resend_requires_failure_unless_forced_and_redo_copy_requires_sent() {
        let s = Store::open_in_memory().unwrap();
        let id = s.insert_message(&new_msg(true), 100).unwrap();
        assert!(s.redo_copy(id, 1).is_err(), "cannot copy a message that was not sent");
        s.claim_transport(100).unwrap();
        s.transport_succeeded(id, None, 101).unwrap();
        assert!(s.resend_transport(id, 200, false).is_err(), "a sent message is not re-sent without force");
        s.resend_transport(id, 200, true).unwrap();
        assert_eq!(s.get_message(id).unwrap().unwrap().transport_status, TransportStatus::Queued);
    }

    #[test]
    fn settings_roundtrip() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.get_setting("k").unwrap(), None);
        s.set_setting("k", "v1").unwrap();
        s.set_setting("k", "v2").unwrap();
        assert_eq!(s.get_setting("k").unwrap().as_deref(), Some("v2"));
    }

    #[test]
    fn failures_are_notified_once_and_again_after_a_manual_retry() {
        let s = Store::open_in_memory().unwrap();
        let id = s.insert_message(&new_msg(true), 100).unwrap();
        assert!(s.take_unnotified_failures().unwrap().is_empty(), "nothing failed yet");
        s.claim_transport(100).unwrap();
        s.transport_failed(id, "550 no such user", None).unwrap();
        assert_eq!(s.take_unnotified_failures().unwrap().len(), 1);
        assert!(s.take_unnotified_failures().unwrap().is_empty(), "notified only once");
        s.resend_transport(id, 200, false).unwrap();
        s.claim_transport(200).unwrap();
        s.transport_succeeded(id, None, 201).unwrap();
        s.claim_copy(201).unwrap();
        s.copy_failed(id, "graph 403", None).unwrap();
        assert_eq!(s.take_unnotified_failures().unwrap().len(), 1, "a copy failure after a successful delivery is reported too");
        s.redo_copy(id, 300).unwrap();
        s.claim_copy(300).unwrap();
        s.copy_failed(id, "graph 403 again", None).unwrap();
        assert_eq!(s.take_unnotified_failures().unwrap().len(), 1, "redoing the copy re-arms the notification");
    }

    #[test]
    fn sent_since_lists_only_recent_deliveries_with_a_provider_id() {
        let s = Store::open_in_memory().unwrap();
        for (t, id) in [(100, Some("<a@x>")), (900, Some("<b@x>")), (950, None)] {
            let m = s.insert_message(&new_msg(false), t).unwrap();
            s.claim_transport(t).unwrap();
            s.transport_succeeded(m, id, t).unwrap();
        }
        let recent = s.list_sent_since(500).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].provider_message_id.as_deref(), Some("<b@x>"));
    }

    #[test]
    fn deferring_does_not_consume_an_attempt() {
        let s = Store::open_in_memory().unwrap();
        let id = s.insert_message(&new_msg(false), 100).unwrap();
        let m = s.claim_transport(100).unwrap().unwrap();
        assert_eq!(m.transport_attempts, 1);
        s.defer_transport(id, 500, "limit reached").unwrap();
        let m = s.get_message(id).unwrap().unwrap();
        assert_eq!((m.transport_status, m.transport_attempts, m.transport_next_at), (TransportStatus::Queued, 0, 500));
        assert_eq!(m.transport_error.as_deref(), Some("limit reached"));
        assert!(s.claim_transport(499).unwrap().is_none() && s.claim_transport(500).unwrap().is_some());
    }

    #[test]
    fn crash_recovery_requeues_interrupted_work() {
        let s = Store::open_in_memory().unwrap();
        let id = s.insert_message(&new_msg(true), 100).unwrap();
        s.claim_transport(100).unwrap();
        s.recover_interrupted().unwrap();
        assert_eq!(s.get_message(id).unwrap().unwrap().transport_status, TransportStatus::Queued);
    }

    #[test]
    fn history_filters_and_purge() {
        let s = Store::open_in_memory().unwrap();
        s.insert_message(&new_msg(false), 100).unwrap();
        let mut other = new_msg(false);
        other.subject = "Quote 7".into();
        other.profile_id = "p-b".into();
        s.insert_message(&other, 200).unwrap();
        assert_eq!(s.list_messages(None, None, 10).unwrap().len(), 2);
        assert_eq!(s.list_messages(Some("p-b"), None, 10).unwrap().len(), 1);
        assert_eq!(s.list_messages(None, Some("invoice"), 10).unwrap().len(), 1);
        assert_eq!(s.list_messages(None, Some("rcpt@"), 10).unwrap().len(), 2);
        // Seuls les messages terminés perdent leur MIME brut.
        assert_eq!(s.purge_raw(1000).unwrap(), 0);
        let m = s.claim_transport(100).unwrap().unwrap();
        s.transport_succeeded(m.id, None, 101).unwrap();
        assert_eq!(s.purge_raw(1000).unwrap(), 1);
        assert!(s.raw_message(m.id).unwrap().is_none());
    }
}
