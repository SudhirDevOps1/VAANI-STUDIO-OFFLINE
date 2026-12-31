use tempfile::tempdir;
use vaani_studio::database::{Database, TranscriptionRecord};

#[test]
fn database_migrations_crud_search_and_backup_restore() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("test.db");
    let db = Database::open(&db_path).unwrap();

    // Fresh DB must report genuine zero stats
    let empty_stats = db.dashboard_stats().unwrap();
    assert_eq!(empty_stats.total_transcriptions, 0);
    assert_eq!(empty_stats.total_audio_bytes, 0);
    assert!(empty_stats.avg_wpm.is_none());

    let rec = TranscriptionRecord {
        id: "tx-1".into(),
        title: "Hindi Meeting Notes".into(),
        transcript_text: "नमस्ते यह ऑफलाइन परीक्षण है।".into(),
        segments_json: "[]".into(),
        language_code: "hi".into(),
        language_name: "Hindi".into(),
        source_type: "live".into(),
        duration_secs: 60.0,
        audio_bytes: 3_840_000,
        word_count: 5,
        wpm: 90.0,
        model_pack_id: "hi-mr-ur".into(),
        created_at: "2026-12-31T10:00:00Z".into(),
        updated_at: "2026-12-31T10:00:00Z".into(),
    };
    db.insert_transcription(&rec).unwrap();

    let stats = db.dashboard_stats().unwrap();
    assert_eq!(stats.total_transcriptions, 1);
    assert_eq!(stats.total_audio_bytes, 3_840_000);
    assert_eq!(stats.avg_wpm, Some(90.0));

    let found = db.search_transcriptions("ऑफलाइन", 10).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "tx-1");

    // Backup & restore verification
    let backup_path = dir.path().join("backup.db");
    db.backup_to(&backup_path).unwrap();
    db.delete_transcription("tx-1").unwrap();
    assert_eq!(db.dashboard_stats().unwrap().total_transcriptions, 0);

    db.restore_from(&backup_path).unwrap();
    assert_eq!(db.dashboard_stats().unwrap().total_transcriptions, 1);
}
