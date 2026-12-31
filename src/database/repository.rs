use chrono::Utc;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, backup::Backup, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::database::migrations::run_migrations;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptionRecord {
    pub id: String,
    pub title: String,
    pub transcript_text: String,
    pub segments_json: String,
    pub language_code: String,
    pub language_name: String,
    pub source_type: String,
    pub duration_secs: f64,
    pub audio_bytes: i64,
    pub word_count: i64,
    pub wpm: f64,
    pub model_pack_id: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledModelRecord {
    pub id: String,
    pub filename: String,
    pub local_path: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub languages_csv: String,
    pub is_active: bool,
    pub verified: bool,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguagePrefRecord {
    pub language_code: String,
    pub is_default: bool,
    pub is_pinned: bool,
    pub auto_detect: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessingSessionRecord {
    pub id: String,
    pub session_type: String,
    pub language_code: String,
    pub model_pack_id: String,
    pub audio_secs: f64,
    pub compute_ms: i64,
    pub status: String,
    pub error_message: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

/// Genuine analytics computed directly from SQLite — zero synthetic placeholders.
#[derive(Debug, Clone, Default)]
pub struct DashboardStats {
    pub total_transcriptions: i64,
    pub total_audio_bytes: i64,
    pub total_duration_secs: f64,
    pub avg_wpm: Option<f64>,
}

pub struct Database {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl Database {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        run_migrations(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn insert_transcription(&self, rec: &TranscriptionRecord) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO transcription_history (
                id, title, transcript_text, segments_json, language_code, language_name,
                source_type, duration_secs, audio_bytes, word_count, wpm, model_pack_id,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                rec.id,
                rec.title,
                rec.transcript_text,
                rec.segments_json,
                rec.language_code,
                rec.language_name,
                rec.source_type,
                rec.duration_secs,
                rec.audio_bytes,
                rec.word_count,
                rec.wpm,
                rec.model_pack_id,
                rec.created_at,
                rec.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn insert_audio_file(
        &self,
        id: &str,
        transcription_id: &str,
        file_path: &str,
        file_name: &str,
        format: &str,
        size_bytes: i64,
        duration_secs: f64,
        sample_rate: i64,
        channels: i64,
    ) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO audio_files (
                id, transcription_id, file_path, file_name, format,
                size_bytes, duration_secs, sample_rate, channels, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                transcription_id,
                file_path,
                file_name,
                format,
                size_bytes,
                duration_secs,
                sample_rate,
                channels,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn update_transcript_text(&self, id: &str, new_text: &str) -> anyhow::Result<()> {
        let word_count = new_text.split_whitespace().count() as i64;
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE transcription_history
             SET transcript_text = ?1, word_count = ?2, updated_at = ?3
             WHERE id = ?4",
            params![new_text, word_count, Utc::now().to_rfc3339(), id],
        )?;
        Ok(())
    }

    pub fn get_transcription(&self, id: &str) -> anyhow::Result<Option<TranscriptionRecord>> {
        let conn = self.conn.lock();
        let rec = conn
            .query_row(
                "SELECT id, title, transcript_text, segments_json, language_code, language_name,
                        source_type, duration_secs, audio_bytes, word_count, wpm, model_pack_id,
                        created_at, updated_at
                 FROM transcription_history WHERE id = ?1",
                params![id],
                row_to_transcription,
            )
            .optional()?;
        Ok(rec)
    }

    pub fn search_transcriptions(&self, query: &str, limit: usize) -> anyhow::Result<Vec<TranscriptionRecord>> {
        let conn = self.conn.lock();
        let q = query.trim();
        let mut results = Vec::new();
        if q.is_empty() {
            let mut stmt = conn.prepare(
                "SELECT id, title, transcript_text, segments_json, language_code, language_name,
                        source_type, duration_secs, audio_bytes, word_count, wpm, model_pack_id,
                        created_at, updated_at
                 FROM transcription_history
                 ORDER BY created_at DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit as i64], row_to_transcription)?;
            for r in rows {
                results.push(r?);
            }
        } else {
            let like = format!("%{q}%");
            let mut stmt = conn.prepare(
                "SELECT id, title, transcript_text, segments_json, language_code, language_name,
                        source_type, duration_secs, audio_bytes, word_count, wpm, model_pack_id,
                        created_at, updated_at
                 FROM transcription_history
                 WHERE title LIKE ?1 OR transcript_text LIKE ?1 OR language_name LIKE ?1
                 ORDER BY created_at DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![like, limit as i64], row_to_transcription)?;
            for r in rows {
                results.push(r?);
            }
        }
        Ok(results)
    }

    pub fn delete_transcription(&self, id: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM transcription_history WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_all_transcriptions(&self) -> anyhow::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM audio_files", [])?;
        tx.execute("DELETE FROM transcription_history", [])?;
        tx.commit()?;
        Ok(())
    }

    pub fn dashboard_stats(&self) -> anyhow::Result<DashboardStats> {
        let conn = self.conn.lock();
        let (count, bytes, duration, avg_wpm): (i64, i64, f64, Option<f64>) = conn.query_row(
            "SELECT
                COUNT(*),
                COALESCE(SUM(audio_bytes), 0),
                COALESCE(SUM(duration_secs), 0.0),
                AVG(CASE WHEN wpm > 0.0 THEN wpm END)
             FROM transcription_history",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        Ok(DashboardStats {
            total_transcriptions: count,
            total_audio_bytes: bytes,
            total_duration_secs: duration,
            avg_wpm,
        })
    }

    pub fn upsert_installed_model(&self, m: &InstalledModelRecord) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO installed_models (
                id, filename, local_path, size_bytes, sha256, languages_csv, is_active, verified, installed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                filename = excluded.filename,
                local_path = excluded.local_path,
                size_bytes = excluded.size_bytes,
                sha256 = excluded.sha256,
                languages_csv = excluded.languages_csv,
                is_active = excluded.is_active,
                verified = excluded.verified,
                installed_at = excluded.installed_at",
            params![
                m.id,
                m.filename,
                m.local_path,
                m.size_bytes,
                m.sha256,
                m.languages_csv,
                i32::from(m.is_active),
                i32::from(m.verified),
                m.installed_at,
            ],
        )?;
        Ok(())
    }

    pub fn remove_installed_model(&self, id: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM installed_models WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_installed_models(&self) -> anyhow::Result<Vec<InstalledModelRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, filename, local_path, size_bytes, sha256, languages_csv, is_active, verified, installed_at
             FROM installed_models",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(InstalledModelRecord {
                id: r.get(0)?,
                filename: r.get(1)?,
                local_path: r.get(2)?,
                size_bytes: r.get(3)?,
                sha256: r.get(4)?,
                languages_csv: r.get(5)?,
                is_active: r.get::<_, i32>(6)? != 0,
                verified: r.get::<_, i32>(7)? != 0,
                installed_at: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO application_settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> anyhow::Result<Option<String>> {
        let conn = self.conn.lock();
        let val = conn
            .query_row(
                "SELECT value FROM application_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val)
    }

    pub fn record_processing_session(&self, s: &ProcessingSessionRecord) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO processing_sessions (
                id, session_type, language_code, model_pack_id, audio_secs, compute_ms,
                status, error_message, started_at, finished_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                s.id,
                s.session_type,
                s.language_code,
                s.model_pack_id,
                s.audio_secs,
                s.compute_ms,
                s.status,
                s.error_message,
                s.started_at,
                s.finished_at,
            ],
        )?;
        Ok(())
    }

    /// Safe online SQLite backup using SQLite's Backup API.
    pub fn backup_to(&self, dest: &Path) -> anyhow::Result<()> {
        let src = self.conn.lock();
        let mut dst = Connection::open(dest)?;
        let backup = Backup::new(&src, &mut dst)?;
        backup.run_to_completion(128, Duration::from_millis(10), None)?;
        Ok(())
    }

    /// Restore from a verified SQLite backup file.
    pub fn restore_from(&self, backup_file: &Path) -> anyhow::Result<()> {
        let src = Connection::open(backup_file)?;
        // Validate that backup contains the expected schema table
        let _: i64 = src.query_row("SELECT COUNT(*) FROM transcription_history", [], |r| r.get(0))?;
        let mut dst = self.conn.lock();
        let backup = Backup::new(&src, &mut dst)?;
        backup.run_to_completion(128, Duration::from_millis(10), None)?;
        Ok(())
    }
}

fn row_to_transcription(r: &rusqlite::Row<'_>) -> rusqlite::Result<TranscriptionRecord> {
    Ok(TranscriptionRecord {
        id: r.get(0)?,
        title: r.get(1)?,
        transcript_text: r.get(2)?,
        segments_json: r.get(3)?,
        language_code: r.get(4)?,
        language_name: r.get(5)?,
        source_type: r.get(6)?,
        duration_secs: r.get(7)?,
        audio_bytes: r.get(8)?,
        word_count: r.get(9)?,
        wpm: r.get(10)?,
        model_pack_id: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}
