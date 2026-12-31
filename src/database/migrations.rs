use rusqlite::Connection;

pub const CURRENT_SCHEMA_VERSION: i32 = 1;

/// Run idempotent versioned SQLite schema migrations inside a transaction.
///
/// Creates all 6 required tables with indexes:
/// - `transcription_history`
/// - `audio_files`
/// - `installed_models`
/// - `language_preferences`
/// - `application_settings`
/// - `processing_sessions`
pub fn run_migrations(conn: &mut Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;",
    )?;

    let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version >= CURRENT_SCHEMA_VERSION {
        return Ok(());
    }

    let tx = conn.transaction()?;
    tx.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS transcription_history (
            id              TEXT PRIMARY KEY,
            title           TEXT NOT NULL,
            transcript_text TEXT NOT NULL,
            segments_json   TEXT NOT NULL DEFAULT '[]',
            language_code   TEXT NOT NULL,
            language_name   TEXT NOT NULL,
            source_type     TEXT NOT NULL CHECK (source_type IN ('live', 'file')),
            duration_secs   REAL NOT NULL DEFAULT 0.0,
            audio_bytes     INTEGER NOT NULL DEFAULT 0,
            word_count      INTEGER NOT NULL DEFAULT 0,
            wpm             REAL NOT NULL DEFAULT 0.0,
            model_pack_id   TEXT NOT NULL DEFAULT '',
            created_at      TEXT NOT NULL,
            updated_at      TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_history_created_at ON transcription_history(created_at DESC);
        CREATE INDEX IF NOT EXISTS idx_history_language ON transcription_history(language_code);
        CREATE INDEX IF NOT EXISTS idx_history_title ON transcription_history(title);

        CREATE TABLE IF NOT EXISTS audio_files (
            id                TEXT PRIMARY KEY,
            transcription_id  TEXT REFERENCES transcription_history(id) ON DELETE CASCADE,
            file_path         TEXT NOT NULL,
            file_name         TEXT NOT NULL,
            format            TEXT NOT NULL,
            size_bytes        INTEGER NOT NULL DEFAULT 0,
            duration_secs     REAL NOT NULL DEFAULT 0.0,
            sample_rate       INTEGER NOT NULL DEFAULT 16000,
            channels          INTEGER NOT NULL DEFAULT 1,
            created_at        TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_audio_files_tx ON audio_files(transcription_id);

        CREATE TABLE IF NOT EXISTS installed_models (
            id              TEXT PRIMARY KEY,
            filename        TEXT NOT NULL,
            local_path      TEXT NOT NULL,
            size_bytes      INTEGER NOT NULL DEFAULT 0,
            sha256          TEXT NOT NULL DEFAULT '',
            languages_csv   TEXT NOT NULL DEFAULT '',
            is_active       INTEGER NOT NULL DEFAULT 0,
            verified        INTEGER NOT NULL DEFAULT 0,
            installed_at    TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS language_preferences (
            language_code   TEXT PRIMARY KEY,
            is_default      INTEGER NOT NULL DEFAULT 0,
            is_pinned       INTEGER NOT NULL DEFAULT 1,
            auto_detect     INTEGER NOT NULL DEFAULT 0,
            updated_at      TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS application_settings (
            key             TEXT PRIMARY KEY,
            value           TEXT NOT NULL,
            updated_at      TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS processing_sessions (
            id              TEXT PRIMARY KEY,
            session_type    TEXT NOT NULL CHECK (session_type IN ('live', 'file', 'batch')),
            language_code   TEXT NOT NULL,
            model_pack_id   TEXT NOT NULL,
            audio_secs      REAL NOT NULL DEFAULT 0.0,
            compute_ms      INTEGER NOT NULL DEFAULT 0,
            status          TEXT NOT NULL,
            error_message   TEXT,
            started_at      TEXT NOT NULL,
            finished_at     TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_sessions_started ON processing_sessions(started_at DESC);

        PRAGMA user_version = 1;
        "#,
    )?;
    tx.commit()?;
    Ok(())
}
