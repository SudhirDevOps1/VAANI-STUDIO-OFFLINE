#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tracing::{error, info};

use vaani_studio::app::controller::AppBackend;
use vaani_studio::asr::TinyAsrEngine;
use vaani_studio::language::{find_language, verified_languages};
use vaani_studio::models::official_model_catalog;
use vaani_studio::performance::SystemMonitor;
use vaani_studio::transcription::{LiveUpdate, LiveVoiceWorker, transcribe_audio_file_job};
use vaani_studio::windows::{TrayHandle, enable_dpi_awareness, set_windows_startup};

slint::include_modules!();

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "vaani_studio=info".into()),
        )
        .init();

    enable_dpi_awareness();
    let _tray = TrayHandle::initialize();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(4)
            .build()?,
    );

    let backend = AppBackend::initialize()?;
    let ui = AppWindow::new()?;

    ui.set_tinyasr_api_version(SharedString::from(format!(
        "v{}",
        TinyAsrEngine::api_version()
    )));
    ui.set_data_directory(SharedString::from(
        backend.data_dir.to_string_lossy().to_string(),
    ));
    ui.set_ffmpeg_available(AppBackend::ffmpeg_detected());

    refresh_all_ui(&ui, &backend);

    // Periodic real hardware telemetry (CPU / RAM / Disk / Process RSS) every 2s
    let ui_perf = ui.as_weak();
    std::thread::Builder::new()
        .name("vaani-perf-monitor".into())
        .spawn(move || {
            let mut monitor = SystemMonitor::new();
            loop {
                let sample = monitor.sample();
                let weak = ui_perf.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = weak.upgrade() {
                        app.set_cpu_usage(sample.cpu_usage_pct);
                        app.set_memory_usage(sample.memory_usage_pct);
                        app.set_disk_usage(sample.disk_usage_pct);
                        app.set_process_ram_label(SharedString::from(format!(
                            "{:.0} MiB",
                            sample.process_rss_mib
                        )));
                    }
                });
                std::thread::sleep(Duration::from_secs(2));
            }
        })?;

    // Language Selection
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_select_language(move |code| {
            let code_str = code.to_string();
            {
                let mut cfg = b.settings.lock();
                cfg.active_language_code = code_str.clone();
                let _ = cfg.save(&b.db);
            }
            let _ = b.ensure_engine_for_language(&code_str);
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    // Auto-detect toggle (TinyLID)
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_toggle_auto_detect(move || {
            {
                let mut cfg = b.settings.lock();
                cfg.auto_detect_language = !cfg.auto_detect_language;
                let _ = cfg.save(&b.db);
            }
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    // Live Voice Typing: Start / Stop Toggle
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_toggle_record(move || {
            let already_running = b.live_worker.lock().is_some();
            if already_running {
                if let Some(mut worker) = b.live_worker.lock().take() {
                    worker.stop();
                }
                if let Some(app) = w.upgrade() {
                    app.set_is_recording(false);
                    app.set_is_paused(false);
                    app.set_sidebar_status("Ready".into());
                }
                return;
            }

            let cfg = b.settings.lock().clone();
            let engine = match b.ensure_engine_for_language(&cfg.active_language_code) {
                Ok(e) => e,
                Err(err) => {
                    if let Some(app) = w.upgrade() {
                        app.set_live_status_line(SharedString::from(format!(
                            "Model required: {err}. Download Silero VAD + language pack in Model Manager."
                        )));
                    }
                    return;
                }
            };

            let lid = if cfg.auto_detect_language {
                b.try_load_lid()
            } else {
                None
            };

            let weak_cb = w.clone();
            let b_cb = Arc::clone(&b);
            match LiveVoiceWorker::start(
                engine,
                lid,
                cfg.active_language_code,
                cfg.auto_detect_language,
                cfg.preferred_mic_name,
                move |update| {
                    let weak = weak_cb.clone();
                    let b_inner = Arc::clone(&b_cb);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = weak.upgrade() {
                            match update {
                                LiveUpdate::AudioLevels(levels) => {
                                    app.set_audio_levels(ModelRc::from(Rc::new(VecModel::from(levels))));
                                }
                                LiveUpdate::DurationSecs(s) => {
                                    *b_inner.live_duration_secs.lock() = s as f64;
                                    app.set_recording_duration(SharedString::from(
                                        AppBackend::format_duration_hms(s),
                                    ));
                                }
                                LiveUpdate::LanguageDetected { code, probability } => {
                                    if let Some(spec) = find_language(&code) {
                                        app.set_active_language_name(spec.name.into());
                                        app.set_language_mode_badge(SharedString::from(format!(
                                            "Auto ({:.0}%)",
                                            probability * 100.0
                                        )));
                                    }
                                }
                                LiveUpdate::Transcript { committed, partial, words } => {
                                    *b_inner.live_words.lock() = words;
                                    app.set_committed_transcript(committed.into());
                                    app.set_partial_transcript(partial.into());
                                }
                                LiveUpdate::Status(msg) => app.set_live_status_line(msg.into()),
                                LiveUpdate::DeviceDisconnected(msg) | LiveUpdate::Error(msg) => {
                                    app.set_live_status_line(msg.into());
                                    app.set_is_recording(false);
                                    app.set_sidebar_status("Ready".into());
                                }
                                LiveUpdate::Finished { committed, words, duration_secs, .. } => {
                                    *b_inner.live_words.lock() = words;
                                    *b_inner.live_duration_secs.lock() = duration_secs;
                                    app.set_committed_transcript(committed.clone().into());
                                    app.set_partial_transcript("".into());
                                    app.set_editor_text(committed.into());
                                    app.set_is_recording(false);
                                    app.set_is_paused(false);
                                    app.set_sidebar_status("Ready".into());
                                    app.set_live_status_line("Transcript finalized locally.".into());
                                }
                            }
                        }
                    });
                },
            ) {
                Ok(worker) => {
                    *b.live_worker.lock() = Some(worker);
                    if let Some(app) = w.upgrade() {
                        app.set_is_recording(true);
                        app.set_is_paused(false);
                        app.set_sidebar_status("Recording".into());
                    }
                }
                Err(e) => error!("Failed to launch live ASR worker: {e}"),
            }
        });
    }

    // Pause / Resume Live Recording
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_pause_resume_record(move || {
            if let Some(app) = w.upgrade() {
                let next_paused = !app.get_is_paused();
                if let Some(ref worker) = *b.live_worker.lock() {
                    worker.set_paused(next_paused);
                }
                app.set_is_paused(next_paused);
                app.set_sidebar_status(if next_paused { "Paused" } else { "Recording" }.into());
            }
        });
    }

    // Stop Live Recording
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_stop_record(move || {
            if let Some(mut worker) = b.live_worker.lock().take() {
                worker.stop();
            }
            if let Some(app) = w.upgrade() {
                app.set_is_recording(false);
                app.set_is_paused(false);
                app.set_sidebar_status("Ready".into());
            }
        });
    }

    // Clear Live Transcript
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_clear_transcript(move || {
            b.live_words.lock().clear();
            *b.live_duration_secs.lock() = 0.0;
            if let Some(app) = w.upgrade() {
                app.set_committed_transcript("".into());
                app.set_partial_transcript("".into());
                app.set_recording_duration("00:00:00".into());
            }
        });
    }

    // Copy & Save Live Transcript
    {
        let w = ui.as_weak();
        ui.on_copy_transcript(move || {
            if let Some(app) = w.upgrade() {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(app.get_committed_transcript().to_string());
                    app.set_live_status_line("Copied transcript to Windows clipboard.".into());
                }
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_save_live_transcript(move || {
            if let Some(app) = w.upgrade() {
                let text = app.get_committed_transcript().to_string();
                if text.trim().is_empty() {
                    app.set_live_status_line("Nothing to save yet.".into());
                    return;
                }
                let words = b.live_words.lock().clone();
                let dur = *b.live_duration_secs.lock();
                let lang = b.settings.lock().active_language_code.clone();
                if let Ok(rec) = b.save_live_record(&text, &words, dur, &lang) {
                    *b.active_editor_id.lock() = Some(rec.id);
                    app.set_live_status_line("Saved transcript to local SQLite history.".into());
                    refresh_all_ui(&app, &b);
                }
            }
        });
    }

    // Audio File Browser & Batch Transcription
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_bg = Arc::clone(&rt);
        ui.on_browse_audio_files(move || {
            let files = rfd::FileDialog::new()
                .add_filter("Audio Files", &["wav", "mp3", "flac", "ogg", "m4a"])
                .pick_files();
            let Some(paths) = files else { return; };
            if paths.is_empty() {
                return;
            }

            let cfg = b.settings.lock().clone();
            let engine = match b.ensure_engine_for_language(&cfg.active_language_code) {
                Ok(e) => e,
                Err(err) => {
                    if let Some(app) = w.upgrade() {
                        app.set_live_status_line(SharedString::from(format!("Model required: {err}")));
                        app.set_active_page(5);
                    }
                    return;
                }
            };

            b.batch_cancel.store(false, Ordering::SeqCst);
            if let Some(app) = w.upgrade() {
                app.set_active_page(2);
                app.set_is_batch_processing(true);
            }

            let b_task = Arc::clone(&b);
            let w_task = w.clone();
            rt_bg.spawn_blocking(move || {
                let mut lid = if cfg.auto_detect_language {
                    b_task.try_load_lid()
                } else {
                    None
                };
                for path in paths {
                    if b_task.batch_cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let outcome = transcribe_audio_file_job(
                        &path,
                        &engine,
                        lid.as_mut(),
                        &cfg.active_language_code,
                        cfg.auto_detect_language,
                        &b_task.batch_cancel,
                        |_| {},
                    );
                    if let Ok(res) = outcome {
                        let now = chrono::Utc::now().to_rfc3339();
                        let id = uuid::Uuid::new_v4().to_string();
                        let lang_name = find_language(&res.language_code)
                            .map(|l| l.name)
                            .unwrap_or("Unknown")
                            .to_string();
                        let wc = res.transcript_text.split_whitespace().count() as i64;
                        let wpm = if res.duration_secs > 1.0 {
                            (wc as f64) / (res.duration_secs as f64 / 60.0)
                        } else {
                            0.0
                        };
                        let rec = vaani_studio::database::TranscriptionRecord {
                            id: id.clone(),
                            title: res.file_name.clone(),
                            transcript_text: res.transcript_text.clone(),
                            segments_json: serde_json::to_string(&res.segments).unwrap_or_default(),
                            language_code: res.language_code.clone(),
                            language_name: lang_name,
                            source_type: "file".to_string(),
                            duration_secs: res.duration_secs as f64,
                            audio_bytes: res.file_size_bytes as i64,
                            word_count: wc,
                            wpm,
                            model_pack_id: engine.pack_id().to_string(),
                            created_at: now.clone(),
                            updated_at: now,
                        };
                        let _ = b_task.db.insert_transcription(&rec);
                        let _ = b_task.db.insert_audio_file(
                            &uuid::Uuid::new_v4().to_string(),
                            &id,
                            &path.to_string_lossy(),
                            &res.file_name,
                            &res.format,
                            res.file_size_bytes as i64,
                            res.duration_secs as f64,
                            res.original_sample_rate as i64,
                            res.original_channels as i64,
                        );
                    }
                }
                let weak_done = w_task.clone();
                let b_done = Arc::clone(&b_task);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = weak_done.upgrade() {
                        app.set_is_batch_processing(false);
                        refresh_all_ui(&app, &b_done);
                    }
                });
            });
        });
    }

    // Cancel Batch
    {
        let b = Arc::clone(&backend);
        ui.on_cancel_batch(move || {
            b.batch_cancel.store(true, Ordering::SeqCst);
        });
    }

    // Model Download (explicit user click only)
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_bg = Arc::clone(&rt);
        ui.on_model_download(move |model_id| {
            let id = model_id.to_string();
            let b_dl = Arc::clone(&b);
            let w_dl = w.clone();
            rt_bg.spawn(async move {
                let res = b_dl
                    .model_manager
                    .download_model(&id, &b_dl.db, |_| {})
                    .await;
                if let Err(e) = res {
                    error!(model_id = %id, "Model download failed: {e}");
                }
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_dl.upgrade() {
                        refresh_all_ui(&app, &b_dl);
                    }
                });
            });
        });
    }

    // Model Activate / Verify / Remove
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_model_remove(move |model_id| {
            let _ = b.model_manager.remove_model(&model_id, &b.db);
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    // Transcript Editor: Save, Copy, Undo, Redo, Replace All, Export
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_editor_save(move |text| {
            if let Some(id) = b.active_editor_id.lock().clone() {
                let _ = b.db.update_transcript_text(&id, &text);
            }
            if let Some(app) = w.upgrade() {
                app.set_editor_notice("Saved changes to SQLite.".into());
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_editor_replace_all(move |find, replace| {
            if find.is_empty() {
                return;
            }
            if let Some(app) = w.upgrade() {
                let current = app.get_editor_text().to_string();
                b.editor_history.lock().push_snapshot(current.clone());
                let updated = current.replace(find.as_str(), replace.as_str());
                app.set_editor_text(updated.into());
                app.set_editor_notice("Replaced all matches.".into());
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_editor_undo(move || {
            if let Some(app) = w.upgrade() {
                let cur = app.get_editor_text().to_string();
                if let Some(prev) = b.editor_history.lock().undo(cur) {
                    app.set_editor_text(prev.into());
                }
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_editor_redo(move || {
            if let Some(app) = w.upgrade() {
                let cur = app.get_editor_text().to_string();
                if let Some(next) = b.editor_history.lock().redo(cur) {
                    app.set_editor_text(next.into());
                }
            }
        });
    }

    {
        let w = ui.as_weak();
        ui.on_editor_copy_all(move || {
            if let Some(app) = w.upgrade() {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(app.get_editor_text().to_string());
                    app.set_editor_notice("Copied to clipboard.".into());
                }
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_editor_export(move |ext| {
            if let Some(app) = w.upgrade() {
                let title = app.get_editor_title().to_string();
                let text = app.get_editor_text().to_string();
                let ext_s = ext.to_string();
                if let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(format!("transcript.{ext_s}"))
                    .save_file()
                {
                    let segs = b
                        .active_editor_id
                        .lock()
                        .as_deref()
                        .and_then(|id| b.db.get_transcription(id).ok().flatten())
                        .map(|r| r.segments_json)
                        .unwrap_or_else(|| "[]".to_string());
                    let lang = app.get_active_language_name().to_string();
                    if b.export_record_to_path(&title, &lang, &text, &segs, &ext_s, &dest).is_ok() {
                        app.set_editor_notice(SharedString::from(format!(
                            "Exported to {}",
                            dest.display()
                        )));
                    }
                }
            }
        });
    }

    // History Search / Open / Delete / Backup / Restore
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_history_search(move |q| {
            if let Some(app) = w.upgrade() {
                let rows = b.db.search_transcriptions(&q, 100).unwrap_or_default();
                app.set_history_items(records_to_history_model(&rows));
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_history_open(move |id| {
            if let Ok(Some(rec)) = b.db.get_transcription(&id) {
                *b.active_editor_id.lock() = Some(rec.id);
                if let Some(app) = w.upgrade() {
                    app.set_editor_title(rec.title.into());
                    app.set_editor_text(rec.transcript_text.into());
                    app.set_editor_metadata(SharedString::from(format!(
                        "Language: {} • Words: {} • Source: {}",
                        rec.language_name, rec.word_count, rec.source_type
                    )));
                    app.set_active_page(3);
                }
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_history_delete(move |id| {
            let _ = b.db.delete_transcription(&id);
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        ui.on_database_backup(move || {
            if let Some(dest) = rfd::FileDialog::new()
                .set_file_name("vaani-studio-backup.db")
                .save_file()
            {
                let _ = b.db.backup_to(&dest);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_database_restore(move || {
            if let Some(src) = rfd::FileDialog::new()
                .add_filter("SQLite Backup", &["db", "sqlite"])
                .pick_file()
            {
                if b.db.restore_from(&src).is_ok() {
                    if let Some(app) = w.upgrade() {
                        refresh_all_ui(&app, &b);
                    }
                }
            }
        });
    }

    // Performance & App Settings Callbacks
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_set_worker_threads(move |n| {
            {
                let mut cfg = b.settings.lock();
                cfg.worker_threads = (n as usize).clamp(1, 16);
                let _ = cfg.save(&b.db);
            }
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_set_beam_width(move |beam| {
            {
                let mut cfg = b.settings.lock();
                cfg.beam_width = (beam as usize).clamp(1, 8);
                let _ = cfg.save(&b.db);
            }
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_toggle_low_cpu(move || {
            {
                let mut cfg = b.settings.lock();
                cfg.low_cpu_mode = !cfg.low_cpu_mode;
                let _ = cfg.save(&b.db);
            }
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_toggle_start_with_windows(move || {
            let next = {
                let mut cfg = b.settings.lock();
                cfg.start_with_windows = !cfg.start_with_windows;
                let _ = cfg.save(&b.db);
                cfg.start_with_windows
            };
            let _ = set_windows_startup(next);
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_clear_all_history(move || {
            let _ = b.db.clear_all_transcriptions();
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }

    // Native Window Controls
    {
        let w = ui.as_weak();
        ui.on_window_minimize(move || {
            if let Some(app) = w.upgrade() {
                app.window().set_minimized(true);
            }
        });
    }
    {
        let w = ui.as_weak();
        ui.on_window_toggle_maximize(move || {
            if let Some(app) = w.upgrade() {
                let cur = app.window().is_maximized();
                app.window().set_maximized(!cur);
            }
        });
    }
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_window_close(move || {
            if let Some(mut worker) = b.live_worker.lock().take() {
                worker.stop();
            }
            if let Some(app) = w.upgrade() {
                let _ = app.hide();
            }
        });
    }

    info!("Vaani Studio UI started");
    ui.run()?;

    // Graceful shutdown of background audio capture
    if let Some(mut worker) = backend.live_worker.lock().take() {
        worker.stop();
    }
    Ok(())
}

fn refresh_all_ui(ui: &AppWindow, backend: &AppBackend) {
    let cfg = backend.settings.lock().clone();
    let stats = backend.db.dashboard_stats().unwrap_or_default();

    let lang_name = find_language(&cfg.active_language_code)
        .map(|l| l.name)
        .unwrap_or("Hindi");
    ui.set_active_language_name(lang_name.into());
    ui.set_language_mode_badge(if cfg.auto_detect_language { "Auto Detect" } else { "Manual" }.into());
    ui.set_auto_detect_language(cfg.auto_detect_language);
    ui.set_worker_threads(cfg.worker_threads as i32);
    ui.set_beam_width(cfg.beam_width as i32);
    ui.set_low_cpu_mode(cfg.low_cpu_mode);
    ui.set_start_with_windows(cfg.start_with_windows);
    ui.set_minimize_to_tray(cfg.minimize_to_tray);
    ui.set_enable_paragraphing(cfg.enable_paragraphing);

    // Genuine SQLite statistics (0 / "— WPM" when empty)
    ui.set_total_transcriptions_text(SharedString::from(stats.total_transcriptions.to_string()));
    ui.set_audio_processed_text(SharedString::from(AppBackend::format_bytes(
        stats.total_audio_bytes.max(0) as u64,
    )));
    ui.set_avg_speed_text(SharedString::from(match stats.avg_wpm {
        Some(wpm) if wpm > 0.0 => format!("{wpm:.1} WPM"),
        _ => "— WPM".to_string(),
    }));

    ui.set_model_ready(backend.active_engine.lock().is_some());

    // Verified languages list
    let langs: Vec<LanguageOption> = verified_languages()
        .iter()
        .map(|l| LanguageOption {
            code: l.code.into(),
            name: l.name.into(),
            native_name: l.native_name.into(),
            pack_id: l.pack_id.into(),
            installed: backend.model_manager.is_installed(l.pack_id)
                && backend.model_manager.is_installed("silero_vad"),
            selected: l.code == cfg.active_language_code,
            wer_note: l.published_benchmark_note.into(),
        })
        .collect();
    ui.set_languages(ModelRc::from(Rc::new(VecModel::from(langs))));

    // Model library entries
    let active_pack = backend
        .active_engine
        .lock()
        .as_ref()
        .map(|e| e.pack_id().to_string())
        .unwrap_or_default();
    let models: Vec<ModelEntry> = official_model_catalog()
        .iter()
        .map(|m| {
            let installed = backend.model_manager.is_installed(m.id);
            ModelEntry {
                id: m.id.into(),
                name: m.display_name.into(),
                languages: m.languages_label.into(),
                size_label: m.approx_size_label.into(),
                filename: m.local_filename.into(),
                installed,
                active: installed && m.id == active_pack,
                downloading: false,
                progress: if installed { 1.0 } else { 0.0 },
                status_text: if installed { "Installed locally" } else { "Not downloaded" }.into(),
                required_core: m.required_core,
            }
        })
        .collect();
    ui.set_model_entries(ModelRc::from(Rc::new(VecModel::from(models))));
    ui.set_storage_usage_label(SharedString::from(format!(
        "{} used",
        AppBackend::format_bytes(backend.model_manager.total_storage_bytes())
    )));

    // History lists
    let all_rows = backend.db.search_transcriptions("", 100).unwrap_or_default();
    let recent: Vec<_> = all_rows.iter().take(3).cloned().collect();
    ui.set_recent_history(records_to_history_model(&recent));
    ui.set_history_items(records_to_history_model(&all_rows));

    // Audio devices
    let devices: Vec<AudioDeviceItem> = AppBackend::list_devices()
        .into_iter()
        .map(|d| AudioDeviceItem {
            id: d.id.into(),
            name: d.name.into(),
            sample_rate: format!("{} Hz", d.sample_rate).into(),
            channels: d.channels as i32,
            is_default: d.is_default,
        })
        .collect();
    ui.set_audio_devices(ModelRc::from(Rc::new(VecModel::from(devices))));
}

fn records_to_history_model(
    rows: &[vaani_studio::database::TranscriptionRecord],
) -> ModelRc<HistoryRow> {
    let mapped: Vec<HistoryRow> = rows
        .iter()
        .map(|r| HistoryRow {
            id: r.id.clone().into(),
            title: r.title.clone().into(),
            timestamp: r.created_at.chars().take(16).collect::<String>().into(),
            duration_label: AppBackend::format_duration_short(r.duration_secs).into(),
            language: r.language_name.clone().into(),
            source_type: r.source_type.clone().into(),
            preview: r.transcript_text.chars().take(120).collect::<String>().into(),
            word_count: r.word_count as i32,
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(mapped)))
}
