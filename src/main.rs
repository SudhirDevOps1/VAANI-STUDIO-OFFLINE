#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tracing::{error, info};

use vaani_studio::app::controller::AppBackend;
use vaani_studio::asr::TinyAsrEngine;
use vaani_studio::language::{find_language, verified_languages};
use vaani_studio::models::{ModelKind, find_catalog_item, official_model_catalog};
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
            let load_res = b.ensure_engine_for_language(&code_str);
            if let Some(app) = w.upgrade() {
                match load_res {
                    Ok(_) => app.set_live_status_line(SharedString::from(format!(
                        "Loaded TinyASR pack for {}. Ready to record.",
                        find_language(&code_str).map(|l| l.name).unwrap_or(&code_str)
                    ))),
                    Err(e) => app.set_live_status_line(SharedString::from(format!(
                        "Pack not installed yet ({e}). Open Model Manager to download."
                    ))),
                }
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
                            "Model required: {err}. Open Model Manager to download Silero VAD + language pack."
                        )));
                        app.set_model_notice("Please download Silero VAD and your desired language pack first.".into());
                        app.set_active_page(5);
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

    // Pause / Resume / Stop / Clear / Copy / Save Live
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

    // Audio File Browser & Batch Transcription with live queue rows
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_bg = Arc::clone(&rt);
        ui.on_browse_audio_files(move || {
            let files = rfd::FileDialog::new()
                .add_filter("Audio & Video Files", &["wav", "mp3", "flac", "ogg", "m4a", "mp4", "mkv", "mov", "webm", "avi"])
                .pick_files();
            let Some(paths) = files else { return; };
            if paths.is_empty() {
                return;
            }

            let (stt_engine_id, whisper_sel, vosk_sel) = w
                .upgrade()
                .map(|app| (app.get_stt_engine(), app.get_selected_whisper_model(), app.get_selected_vosk_model()))
                .unwrap_or((0, 0, 0));

            // If user manually selected Whisper.cpp (1) or Vosk (2) in Audio Transcription Studio:
            if stt_engine_id == 1 || stt_engine_id == 2 {
                let first_path = paths[0].clone();
                let data_dir = b.data_dir.clone();
                let lang = b.settings.lock().active_language_code.clone();
                let b_alt = Arc::clone(&b);
                let w_alt = w.clone();

                if stt_engine_id == 1 {
                    let chosen_id = match whisper_sel {
                        1 => Some("whisper-tiny"),
                        2 => Some("whisper-base"),
                        3 => Some("whisper-small"),
                        4 => Some("whisper-large-v3-turbo-q5"),
                        5 => Some("whisper-medium"),
                        _ => None,
                    };
                    let model_path = chosen_id
                        .and_then(|id| find_catalog_item(id).map(|item| b.model_manager.local_path(item)))
                        .filter(|p| p.exists())
                        .or_else(|| {
                            if chosen_id.is_none() {
                                b.model_manager.first_installed_by_kind(ModelKind::WhisperCpp)
                            } else {
                                None
                            }
                        });
                    let Some(mp) = model_path else {
                        if let Some(app) = w.upgrade() {
                            app.set_stt_notice("Selected Whisper.cpp model is not downloaded yet. Click 'Download Models →' (Whisper.cpp tab) first!".into());
                        }
                        return;
                    };
                    if let Some(app) = w.upgrade() {
                        app.set_busy_active(true); app.set_busy_progress(-1.0); app.set_busy_label("Transcribing offline via Whisper.cpp...".into()); app.set_stt_notice("Transcribing offline via Whisper.cpp (converting to 16kHz WAV)...".into());
                        app.set_is_batch_processing(true);
                    }
                    rt_bg.spawn_blocking(move || {
                        let res = vaani_studio::asr::whisper_cpp::transcribe_with_whisper_cpp(&data_dir, &mp, &first_path, &lang);
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_alt.upgrade() {
                                app.set_is_batch_processing(false); app.set_busy_active(false);
                                match res {
                                    Ok(text) => {
                                        let title = first_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Whisper.cpp Transcript".into());
                                        let _ = b_alt.save_live_record(&text, &[], 0.0, &lang);
                                        app.set_editor_title(title.into());
                                        app.set_editor_text(text.into());
                                        app.set_stt_notice("Whisper.cpp transcription complete! Opened in Transcript Editor.".into());
                                        app.set_active_page(3);
                                        refresh_all_ui(&app, &b_alt);
                                    }
                                    Err(e) => app.set_stt_notice(SharedString::from(format!("{e}"))),
                                }
                            }
                        });
                    });
                } else {
                    let vosk_id = if vosk_sel == 1 { "vosk-en-in-small" } else { "vosk-hi-small" };
                    let model_dir = find_catalog_item(vosk_id)
                        .map(|item| b.model_manager.local_path(item))
                        .filter(|p| p.is_dir())
                        .or_else(|| b.model_manager.first_installed_by_kind(ModelKind::Vosk));
                    let Some(md) = model_dir else {
                        if let Some(app) = w.upgrade() {
                            app.set_stt_notice("Selected Vosk model is not downloaded yet. Click 'Download Models →' (Vosk tab) first!".into());
                        }
                        return;
                    };
                    if let Some(app) = w.upgrade() {
                        app.set_busy_active(true); app.set_busy_progress(-1.0); app.set_busy_label("Transcribing offline via Vosk Kaldi...".into()); app.set_stt_notice("Transcribing offline via Vosk Kaldi...".into());
                        app.set_is_batch_processing(true);
                    }
                    rt_bg.spawn_blocking(move || {
                        let res = vaani_studio::asr::vosk_runner::transcribe_with_vosk(&data_dir, &md, &first_path);
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_alt.upgrade() {
                                app.set_is_batch_processing(false); app.set_busy_active(false);
                                match res {
                                    Ok(text) => {
                                        let title = first_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Vosk Transcript".into());
                                        let _ = b_alt.save_live_record(&text, &[], 0.0, &lang);
                                        app.set_editor_title(title.into());
                                        app.set_editor_text(text.into());
                                        app.set_stt_notice("Vosk transcription complete! Opened in Transcript Editor.".into());
                                        app.set_active_page(3);
                                        refresh_all_ui(&app, &b_alt);
                                    }
                                    Err(e) => app.set_stt_notice(SharedString::from(format!("{e}"))),
                                }
                            }
                        });
                    });
                }
                return;
            }

            let cfg = b.settings.lock().clone();
            let engine = match b.ensure_engine_for_language(&cfg.active_language_code) {
                Ok(e) => e,
                Err(err) => {
                    if let Some(app) = w.upgrade() {
                        app.set_model_notice(SharedString::from(format!(
                            "Model required before transcribing audio: {err}"
                        )));
                        app.set_active_page(5);
                    }
                    return;
                }
            };

            b.batch_cancel.store(false, Ordering::SeqCst);

            let job_ids: Vec<String> = paths.iter().map(|_| uuid::Uuid::new_v4().to_string()).collect();
            let initial_rows: Vec<AudioJobRow> = paths
                .iter()
                .zip(job_ids.iter())
                .map(|(p, jid)| AudioJobRow {
                    id: jid.clone().into(),
                    filename: p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "audio".into()).into(),
                    format: p.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_else(|| "AUDIO".into()).into(),
                    duration_label: "Queued".into(),
                    status: "Queued".into(),
                    progress: 0.0,
                    transcript_preview: "".into(),
                })
                .collect();

            if let Some(app) = w.upgrade() {
                app.set_audio_jobs(ModelRc::from(Rc::new(VecModel::from(initial_rows))));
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

                for (idx, (path, job_id)) in paths.into_iter().zip(job_ids.into_iter()).enumerate() {
                    if b_task.batch_cancel.load(Ordering::Relaxed) {
                        update_audio_job_row(&w_task, idx, None, "Cancelled", 0.0);
                        break;
                    }
                    update_audio_job_row(&w_task, idx, None, "Transcribing...", 0.1);

                    let w_prog = w_task.clone();
                    let outcome = transcribe_audio_file_job(
                        &path,
                        &engine,
                        lid.as_mut(),
                        &cfg.active_language_code,
                        cfg.auto_detect_language,
                        &b_task.batch_cancel,
                        move |p| {
                            update_audio_job_row(&w_prog, idx, None, "Transcribing...", p);
                        },
                    );

                    match outcome {
                        Ok(res) => {
                            let now = chrono::Utc::now().to_rfc3339();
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
                                id: job_id.clone(),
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
                                &job_id,
                                &path.to_string_lossy(),
                                &res.file_name,
                                &res.format,
                                res.file_size_bytes as i64,
                                res.duration_secs as f64,
                                res.original_sample_rate as i64,
                                res.original_channels as i64,
                            );
                            let dur_lbl = AppBackend::format_duration_short(res.duration_secs as f64);
                            update_audio_job_row(&w_task, idx, Some(dur_lbl), "Completed", 1.0);
                        }
                        Err(e) => {
                            error!("Batch file transcription error: {e}");
                            update_audio_job_row(&w_task, idx, None, &format!("Error: {e}"), 0.0);
                        }
                    }
                }

                let weak_done = w_task.clone();
                let b_done = Arc::clone(&b_task);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = weak_done.upgrade() {
                        app.set_is_batch_processing(false); app.set_busy_active(false);
                        refresh_all_ui(&app, &b_done);
                    }
                });
            });
        });
    }

    // Cancel Batch, Open Job in Editor, Export Job
    {
        let b = Arc::clone(&backend);
        ui.on_cancel_batch(move || {
            b.batch_cancel.store(true, Ordering::SeqCst);
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_open_job_in_editor(move |job_id| {
            open_record_in_editor(&b, &w, &job_id);
        });
    }

    {
        let b = Arc::clone(&backend);
        ui.on_export_job(move |job_id, ext| {
            if let Ok(Some(rec)) = b.db.get_transcription(&job_id) {
                let ext_s = ext.to_string();
                if let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(format!("{}.{ext_s}", rec.title))
                    .save_file()
                {
                    let _ = b.export_record_to_path(
                        &rec.title,
                        &rec.language_name,
                        &rec.transcript_text,
                        &rec.segments_json,
                        &ext_s,
                        &dest,
                    );
                }
            }
        });
    }

    // Model Download with live progress + Activate + Verify + Remove
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_bg = Arc::clone(&rt);
        ui.on_model_download(move |model_id| {
            let id = model_id.to_string();
            update_model_row_progress(&w, &id, true, 0.02, "Starting download...");
            let b_dl = Arc::clone(&b);
            let w_dl = w.clone();
            rt_bg.spawn(async move {
                if id != "silero_vad" && id != "tinylid" && id != "tinypar" && !b_dl.model_manager.is_installed("silero_vad") {
                    update_model_row_progress(&w_dl, "silero_vad", true, 0.05, "Auto-installing required Silero VAD...");
                    let _ = b_dl.model_manager.download_model("silero_vad", &b_dl.db, |_| {}).await;
                }
                let w_prog = w_dl.clone();
                let id_prog = id.clone();
                let res = b_dl
                    .model_manager
                    .download_model(&id, &b_dl.db, move |p| {
                        update_model_row_progress(&w_prog, &id_prog, true, p, "Downloading from HuggingFace...");
                    })
                    .await;
                let notice = match res {
                    Ok(_) => format!("Downloaded and verified '{id}' locally."),
                    Err(e) => {
                        error!(model_id = %id, "Model download failed: {e}");
                        format!("Download failed for '{id}': {e}")
                    }
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_dl.upgrade() {
                        app.set_model_notice(notice.into());
                        refresh_all_ui(&app, &b_dl);
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_model_activate(move |model_id| {
            let id = model_id.to_string();
            let notice = match find_catalog_item(&id) {
                Some(item) if item.kind == ModelKind::AsrPack => {
                    let lang_for_pack = verified_languages()
                        .iter()
                        .find(|l| l.pack_id == id)
                        .map(|l| l.code)
                        .unwrap_or("hi");
                    {
                        let mut cfg = b.settings.lock();
                        cfg.active_language_code = lang_for_pack.to_string();
                        let _ = cfg.save(&b.db);
                    }
                    match b.ensure_engine_for_language(lang_for_pack) {
                        Ok(_) => format!("Loaded TinyASR pack '{id}' into memory."),
                        Err(e) => format!("Could not load '{id}': {e}"),
                    }
                }
                Some(item) if item.kind == ModelKind::PiperTts => {
                    if let Some(app) = w.upgrade() {
                        let p_idx = match item.id {
                            "piper-hi-pratham" => 1,
                            "piper-en-amy" => 2,
                            "piper-en-ryan" => 3,
                            _ => 0,
                        };
                        app.set_selected_piper_voice(p_idx);
                        app.set_active_piper_voice(item.display_name.into());
                        app.set_tts_engine(1);
                        app.set_tts_status(SharedString::from(format!("Active Piper Voice: {} — ready to Speak Aloud!", item.display_name)));
                        app.set_active_page(11);
                    }
                    format!("Activated Piper voice '{}' in TTS Voice Studio!", item.display_name)
                }
                Some(item) if item.kind == ModelKind::Translate => {
                    if let Some(app) = w.upgrade() {
                        app.set_translate_engine(if item.id == "indic-chat-mt-small" { 2 } else { 1 });
                        app.set_active_page(13);
                    }
                    format!("Activated offline translator '{}' in Translate Studio!", item.display_name)
                }
                Some(item) if item.kind == ModelKind::IndicTts => {
                    if let Some(app) = w.upgrade() {
                        let idx = match item.id {
                            "mithi-tiny" => 1,
                            "vachik-spanda-hindi-5m" => 2,
                            "vachik-bhava-indic-82m" => 3,
                            _ => 0,
                        };
                        app.set_selected_indic_model(idx);
                        app.set_tts_engine(4);
                        app.set_tts_status(SharedString::from(format!("Selected {} — click Speak Aloud or Save Offline WAV!", item.display_name)));
                        app.set_active_page(11);
                    }
                    format!("Activated '{}' in TTS Voice Studio (Mithi / Vachik tab)!", item.display_name)
                }
                Some(item) if item.kind == ModelKind::WhisperCpp => {
                    if let Some(app) = w.upgrade() {
                        app.set_stt_engine(1);
                        app.set_active_page(2);
                    }
                    format!("Opened Audio Transcription with Whisper.cpp '{}'!", item.display_name)
                }
                Some(item) if item.kind == ModelKind::Vosk || item.kind == ModelKind::IndicStt => {
                    if let Some(app) = w.upgrade() {
                        app.set_stt_engine(2);
                        app.set_active_page(2);
                    }
                    format!("Opened Audio Transcription with '{}'!", item.display_name)
                }
                Some(item) if item.kind == ModelKind::VocalSep => {
                    if let Some(app) = w.upgrade() {
                        let s_idx = match item.id {
                            "uvr-mdx-inst-hq3" => 1,
                            "uvr-mdx-kara-2" => 2,
                            "uvr-de-echo" => 3,
                            _ => 0,
                        };
                        app.set_selected_sep_model(s_idx);
                        app.set_sep_status(SharedString::from(format!(
                            "Selected {} — choose a song or video and click Remove Music & Extract Clean Vocals!",
                            item.display_name
                        )));
                        app.set_active_page(15);
                    }
                    format!("Activated '{}' in Vocal Remover / Stems Studio!", item.display_name)
                }
                Some(_) => format!("Core helper '{id}' is loaded automatically when needed."),
                None => format!("Unknown model '{id}'."),
            };
            if let Some(app) = w.upgrade() {
                app.set_model_notice(notice.into());
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_model_verify(move |model_id| {
            let id = model_id.to_string();
            let notice = if let Some(item) = find_catalog_item(&id) {
                match b.model_manager.verify_model_file(item) {
                    Ok(true) => format!("Verified '{id}': integrity OK."),
                    Ok(false) => format!("Verification failed for '{id}': file is missing or corrupted. Please re-download."),
                    Err(e) => format!("Verification error for '{id}': {e}"),
                }
            } else {
                format!("Unknown model '{id}'.")
            };
            if let Some(app) = w.upgrade() {
                app.set_model_notice(notice.into());
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_model_remove(move |model_id| {
            let _ = b.model_manager.remove_model(&model_id, &b.db);
            if let Some(app) = w.upgrade() {
                app.set_model_notice(SharedString::from(format!("Removed '{model_id}' from local storage.")));
                refresh_all_ui(&app, &b);
            }
        });
    }

    // Audio Device Selection & Refresh
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_select_audio_device(move |dev_id| {
            let devices = AppBackend::list_devices();
            if let Some(found) = devices.into_iter().find(|d| d.id == dev_id.as_str()) {
                let mut cfg = b.settings.lock();
                cfg.preferred_mic_name = Some(found.name);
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
        ui.on_refresh_audio_devices(move || {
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
            open_record_in_editor(&b, &w, &id);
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

    // Performance & App Settings Callbacks (all wired!)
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
        ui.on_toggle_minimize_to_tray(move || {
            {
                let mut cfg = b.settings.lock();
                cfg.minimize_to_tray = !cfg.minimize_to_tray;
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
        ui.on_toggle_paragraphing(move || {
            {
                let mut cfg = b.settings.lock();
                cfg.enable_paragraphing = !cfg.enable_paragraphing;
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
        ui.on_clear_all_history(move || {
            let _ = b.db.clear_all_transcriptions();
            if let Some(app) = w.upgrade() {
                refresh_all_ui(&app, &b);
            }
        });
    }


    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_bg = Arc::clone(&rt);
        ui.on_quick_setup_models(move || {
            let b_dl = Arc::clone(&b);
            let w_dl = w.clone();
            rt_bg.spawn(async move {
                for id in ["silero_vad", "hi-mr-ur", "en-ru-uk"] {
                    if b_dl.model_manager.is_installed(id) {
                        continue;
                    }
                    update_model_row_progress(&w_dl, id, true, 0.05, "Quick Setup downloading...");
                    let w_prog = w_dl.clone();
                    let id_s = id.to_string();
                    let _ = b_dl
                        .model_manager
                        .download_model(id, &b_dl.db, move |p| {
                            update_model_row_progress(&w_prog, &id_s, true, p, "Quick Setup downloading...");
                        })
                        .await;
                }
                let lang = b_dl.settings.lock().active_language_code.clone();
                let _ = b_dl.ensure_engine_for_language(&lang);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_dl.upgrade() {
                        app.set_model_notice("Quick Setup complete! Silero VAD + Hindi/Marathi/Urdu + English packs are ready.".into());
                        refresh_all_ui(&app, &b_dl);
                    }
                });
            });
        });
    }


    // Populate local Windows TTS voices & API settings
    let local_voices = vaani_studio::tts::list_local_windows_voices();
    let shared_voices: Vec<SharedString> = local_voices.iter().map(|v| SharedString::from(v.as_str())).collect();
    ui.set_local_tts_voices(ModelRc::from(Rc::new(VecModel::from(shared_voices))));
    {
        let cfg = backend.settings.lock().clone();
        ui.set_api_base_url(cfg.api_base_url.into());
        ui.set_api_key(cfg.api_key.into());
        ui.set_cloud_stt_model(cfg.cloud_stt_model.into());
        ui.set_cloud_tts_model(cfg.cloud_tts_model.into());
        ui.set_cloud_tts_voice(cfg.cloud_tts_voice.into());
    }

    let latest_update_url = Arc::new(parking_lot::Mutex::new(
        "https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/latest".to_string(),
    ));

    // Startup GitHub Release update check (non-blocking)
    {
        let w_up = ui.as_weak();
        let url_store = Arc::clone(&latest_update_url);
        rt.spawn(async move {
            if let Ok(info) = vaani_studio::updater::check_for_updates(env!("CARGO_PKG_VERSION")).await {
                *url_store.lock() = info.installer_url.unwrap_or(info.release_url);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_up.upgrade() {
                        if info.update_available {
                            app.set_update_available(true);
                            app.set_update_label(SharedString::from(format!("Update v{} Available", info.latest_version)));
                            app.set_update_status_text(SharedString::from(format!("New version v{} available!", info.latest_version)));
                        } else {
                            app.set_update_status_text(SharedString::from(format!("v{} (Up to date)", info.current_version)));
                        }
                    }
                });
            }
        });
    }

    {
        let w_up = ui.as_weak();
        let rt_up = Arc::clone(&rt);
        let url_store = Arc::clone(&latest_update_url);
        ui.on_check_updates_now(move || {
            let w_inner = w_up.clone();
            let u_inner = Arc::clone(&url_store);
            rt_up.spawn(async move {
                let res = vaani_studio::updater::check_for_updates(env!("CARGO_PKG_VERSION")).await;
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_inner.upgrade() {
                        match res {
                            Ok(info) if info.update_available => {
                                *u_inner.lock() = info.installer_url.unwrap_or(info.release_url);
                                app.set_update_available(true);
                                app.set_update_label(SharedString::from(format!("Update v{} Available", info.latest_version)));
                                app.set_update_status_text(SharedString::from(format!("New version v{} available!", info.latest_version)));
                            }
                            Ok(info) => {
                                app.set_update_status_text(SharedString::from(format!("v{} — You are on the latest version.", info.current_version)));
                            }
                            Err(e) => {
                                app.set_update_status_text(SharedString::from(format!("Update check offline/unavailable ({e})")));
                            }
                        }
                    }
                });
            });
        });
    }

    {
        let url_store = Arc::clone(&latest_update_url);
        ui.on_open_external_url(move |url| {
        vaani_studio::updater::open_url_in_browser(&url);
    });

    let rt_self_up = Arc::clone(&rt);
        let w_self_up = ui.as_weak();
        let update_in_progress = Arc::new(std::sync::atomic::AtomicBool::new(false));
        ui.on_open_update_url(move || {
            if update_in_progress.swap(true, Ordering::SeqCst) {
                return;
            }
            let url = url_store.lock().clone();
            if !vaani_studio::updater::is_trusted_release_url(&url) {
                update_in_progress.store(false, Ordering::SeqCst);
                vaani_studio::updater::open_url_in_browser(&url);
                return;
            }
            let w_cb = w_self_up.clone();
            let flag = Arc::clone(&update_in_progress);
            if let Some(app) = w_cb.upgrade() {
                app.set_update_label("Downloading Update 0%...".into());
                app.set_update_status_text("Downloading Vaani Studio Setup installer...".into());
            }
            rt_self_up.spawn(async move {
                let w_prog = w_cb.clone();
                let res = vaani_studio::updater::download_installer(&url, move |p| {
                    let pct = (p * 100.0).round() as u32;
                    let w_p = w_prog.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w_p.upgrade() {
                            app.set_update_label(SharedString::from(format!("Downloading {pct}%...")));
                        }
                    });
                })
                .await;

                match res {
                    Ok(exe_path) => {
                        let w_fin = w_cb.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_fin.upgrade() {
                                app.set_update_label("Installing & Restarting...".into());
                                app.set_update_status_text("Launching setup installer — Vaani Studio will restart automatically.".into());
                            }
                        });
                        if vaani_studio::updater::launch_installer_silent(&exe_path).is_ok() {
                            tokio::time::sleep(Duration::from_millis(600)).await;
                            let _ = slint::invoke_from_event_loop(move || {
                                let _ = slint::quit_event_loop();
                            });
                        } else {
                            flag.store(false, Ordering::SeqCst);
                            vaani_studio::updater::open_url_in_browser(&url);
                        }
                    }
                    Err(e) => {
                        flag.store(false, Ordering::SeqCst);
                        let msg = format!("Auto-download failed ({e}) — opening browser...");
                        let w_err = w_cb.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_err.upgrade() {
                                app.set_update_label("Retry Update".into());
                                app.set_update_status_text(msg.into());
                            }
                        });
                        vaani_studio::updater::open_url_in_browser(&url);
                    }
                }
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_save_api_settings(move |base, key, stt_m, tts_m, tts_v| {
            {
                let mut cfg = b.settings.lock();
                cfg.api_base_url = base.to_string();
                cfg.api_key = key.to_string();
                cfg.cloud_stt_model = stt_m.to_string();
                cfg.cloud_tts_model = tts_m.to_string();
                cfg.cloud_tts_voice = tts_v.to_string();
                let _ = cfg.save(&b.db);
            }
            if let Some(app) = w.upgrade() {
                app.set_settings_notice("Saved API settings locally.".into());
            }
        });
    }

    // TTS Studio: 4 Engines (0=SAPI, 1=Piper Neural Hindi Offline, 2=Edge Neural Free, 3=Cloud API) + Instant Stop
    let tts_stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let stop_f = Arc::clone(&tts_stop_flag);
        let w = ui.as_weak();
        ui.on_tts_stop(move || {
            stop_f.store(true, Ordering::SeqCst);
            if let Some(app) = w.upgrade() {
                app.set_tts_speaking(false); app.set_busy_active(false);
                app.set_tts_status("Stopped playback.".into());
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_p = Arc::clone(&rt);
        ui.on_tts_install_piper(move || {
            let b_in = Arc::clone(&b);
            let w_in = w.clone();
            if let Some(app) = w_in.upgrade() {
                app.set_piper_installing(true);
                app.set_tts_status("Downloading official Piper Windows engine (0%)...".into());
            }
            rt_p.spawn(async move {
                let w_prog = w_in.clone();
                let res = vaani_studio::tts::install_piper_windows_engine(&b_in.data_dir, move |p| {
                    let pct = (p * 100.0).round() as u32;
                    let wp = w_prog.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = wp.upgrade() {
                            app.set_tts_status(SharedString::from(format!("Downloading official Piper Windows engine ({pct}%)...")));
                        }
                    });
                })
                .await;
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_in.upgrade() {
                        app.set_piper_installing(false);
                        match res {
                            Ok(_) => {
                                app.set_piper_engine_installed(true);
                                app.set_tts_status("Piper Windows engine ready! Select Priyamvada or Pratham and click Speak Aloud.".into());
                            }
                            Err(e) => app.set_tts_status(SharedString::from(format!("Piper install failed: {e}"))),
                        }
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_tts = Arc::clone(&rt);
        let voices = local_voices.clone();
        let stop_f = Arc::clone(&tts_stop_flag);
        ui.on_tts_speak_now(move |text, engine_id, voice_idx, piper_idx, edge_idx, rate, vocal_preset_id| {
            stop_f.store(false, Ordering::SeqCst);
            if let Some(app) = w.upgrade() {
                app.set_tts_speaking(true); app.set_busy_active(true); app.set_busy_progress(-1.0); app.set_busy_label("Synthesizing speech...".into());
                app.set_tts_status("Synthesizing speech...".into());
            }
            let txt = text.to_string();
            let v_name = voices.get(voice_idx as usize).cloned().unwrap_or_else(|| "System Default Voice".into());
            let piper_id = vaani_studio::tts::PIPER_VOICE_OPTIONS
                .get(piper_idx as usize)
                .map(|(id, _)| *id)
                .unwrap_or("piper-hi-priyamvada");
            let (edge_code, edge_locale) = vaani_studio::tts::EDGE_NEURAL_VOICES
                .get(edge_idx as usize)
                .map(|(c, loc, _)| (c.to_string(), loc.to_string()))
                .unwrap_or_else(|| ("hi-IN-SwaraNeural".to_string(), "hi-IN".to_string()));
            let w_cb = w.clone();
            let b_cb = Arc::clone(&b);
            let sf = Arc::clone(&stop_f);

            match engine_id {
                1 => {
                    let data_dir = b_cb.data_dir.clone();
                    let model_path = find_catalog_item(piper_id)
                        .map(|item| b_cb.model_manager.local_path(item))
                        .filter(|p| p.exists())
                        .or_else(|| b_cb.model_manager.first_installed_by_kind(ModelKind::PiperTts));
                    rt_tts.spawn_blocking(move || {
                        let msg = match model_path {
                            Some(mp) => {
                                let tmp = data_dir.join("piper_speak_tmp.wav");
                                match vaani_studio::tts::synthesize_piper_wav(&data_dir, &txt, &mp, rate, &tmp, &sf) {
                                    Ok(true) => {
                                        let w_play = w_cb.clone();
                                        let _ = slint::invoke_from_event_loop(move || {
                                            if let Some(app) = w_play.upgrade() {
                                                app.set_tts_status("Playing Piper Neural Hindi audio... (click Stop to cancel)".into());
                                            }
                                        });
                                        let play_target = if vocal_preset_id > 0 {
                                            let mastered = data_dir.join("piper_mastered_tmp.wav");
                                            if vaani_studio::audio::master_audio_file_to_wav(&tmp, &mastered, vaani_studio::audio::VocalPreset::from_id(vocal_preset_id), true).is_ok() { mastered } else { tmp.clone() }
                                        } else { tmp.clone() };
                                        match vaani_studio::tts::play_audio_file_cancellable(&play_target, Arc::clone(&sf)) {
                                            Ok(true) => "Finished speaking via Piper Neural Offline Hindi TTS.".to_string(),
                                            Ok(false) => "Stopped playback.".to_string(),
                                            Err(e) => format!("Audio playback error: {e}"),
                                        }
                                    }
                                    Ok(false) => "Stopped.".to_string(),
                                    Err(e) => format!("{e}"),
                                }
                            }
                            None => "Download Piper Hindi Female (Priyamvada) or Male (Pratham) in Model Manager first.".to_string(),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_speaking(false); app.set_busy_active(false); app.set_tts_status(msg.into()); }
                        });
                    });
                }
                2 => {
                    let data_dir = b_cb.data_dir.clone();
                    rt_tts.spawn(async move {
                        let tmp = data_dir.join("edge_speak_tmp.mp3");
                        let msg = match vaani_studio::tts::synthesize_edge_tts_mp3_async(
                            &txt, &edge_code, &edge_locale, rate, &tmp, Arc::clone(&sf),
                        ).await {
                            Ok(true) => {
                                let w_play = w_cb.clone();
                                let ec = edge_code.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(app) = w_play.upgrade() {
                                        app.set_tts_status(SharedString::from(format!("Playing Edge Neural audio ({ec})... (click Stop to cancel)")));
                                    }
                                });
                                let sf_play = Arc::clone(&sf);
                                let vp_id = vocal_preset_id;
                                let d_dir = data_dir.clone();
                                match tokio::task::spawn_blocking(move || {
                                    let play_target = if vp_id > 0 {
                                        let mastered = d_dir.join("edge_mastered_tmp.wav");
                                        if vaani_studio::audio::master_audio_file_to_wav(&tmp, &mastered, vaani_studio::audio::VocalPreset::from_id(vp_id), true).is_ok() { mastered } else { tmp.clone() }
                                    } else { tmp.clone() };
                                    vaani_studio::tts::play_audio_file_cancellable(&play_target, sf_play)
                                }).await {
                                    Ok(Ok(true)) => format!("Finished speaking via Edge Neural TTS ({edge_code})."),
                                    Ok(Ok(false)) => "Stopped playback.".to_string(),
                                    Ok(Err(e)) => format!("Audio playback error: {e}"),
                                    Err(e) => format!("Playback task error: {e}"),
                                }
                            }
                            Ok(false) => "Stopped.".to_string(),
                            Err(e) => format!("{e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_speaking(false); app.set_busy_active(false); app.set_tts_status(msg.into()); }
                        });
                    });
                }
                4 => {
                    // Indic Neural TTS (Mithi v1 Edge / Mithi Tiny / Vachik Spanda 5M / Vachik Bhava 82M)
                    let models_dir = b_cb.model_manager.models_dir().to_path_buf();
                    let data_dir = b_cb.data_dir.clone();
                    let (ind_idx, mv_idx) = w_cb.upgrade().map(|a| (a.get_selected_indic_model(), a.get_selected_mithi_voice())).unwrap_or((0, 0));
                    let model_id = vaani_studio::tts::INDIC_TTS_MODELS.get(ind_idx as usize).map(|(id, _)| *id).unwrap_or("mithi-v1-edge").to_string();
                    let voice_nm = vaani_studio::tts::MITHI_VOICE_NAMES.get(mv_idx as usize).copied().unwrap_or("charvi").to_string();
                    rt_tts.spawn_blocking(move || {
                        let tmp = data_dir.join("indic_tts_speak_tmp.wav");
                        let msg = match vaani_studio::tts::synthesize_indic_tts_wav(&models_dir, &model_id, &voice_nm, &txt, &tmp) {
                            Ok(_) => {
                                let play_target = if vocal_preset_id > 0 {
                                    let mastered = data_dir.join("indic_tts_mastered_tmp.wav");
                                    if vaani_studio::audio::master_audio_file_to_wav(&tmp, &mastered, vaani_studio::audio::VocalPreset::from_id(vocal_preset_id), true).is_ok() { mastered } else { tmp.clone() }
                                } else { tmp.clone() };
                                match vaani_studio::tts::play_audio_file_cancellable(&play_target, Arc::clone(&sf)) {
                                    Ok(true) => format!("Finished speaking via {model_id} (100% Offline)!"),
                                    Ok(false) => "Stopped playback.".to_string(),
                                    Err(e) => format!("Playback error: {e}"),
                                }
                            }
                            Err(e) => format!("{e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_speaking(false); app.set_busy_active(false); app.set_tts_status(msg.into()); }
                        });
                    });
                }
                3 => {
                    let cfg = b_cb.settings.lock().clone();
                    let data_dir = b_cb.data_dir.clone();
                    let tmp = data_dir.join("cloud_tts_tmp.mp3");
                    rt_tts.spawn(async move {
                        let req = vaani_studio::tts::TtsRequest {
                            text: txt, use_cloud_api: true, local_voice: v_name, rate, volume: 100,
                            api_base_url: cfg.api_base_url, api_key: cfg.api_key,
                            api_model: cfg.cloud_tts_model, api_voice: cfg.cloud_tts_voice,
                        };
                        let msg = match vaani_studio::tts::synthesize_cloud_api(&req, &tmp).await {
                            Ok(_) => {
                                let sf_play = Arc::clone(&sf);
                                let vp_id = vocal_preset_id;
                                let d_dir = data_dir.clone();
                                match tokio::task::spawn_blocking(move || {
                                    let play_target = if vp_id > 0 {
                                        let mastered = d_dir.join("edge_mastered_tmp.wav");
                                        if vaani_studio::audio::master_audio_file_to_wav(&tmp, &mastered, vaani_studio::audio::VocalPreset::from_id(vp_id), true).is_ok() { mastered } else { tmp.clone() }
                                    } else { tmp.clone() };
                                    vaani_studio::tts::play_audio_file_cancellable(&play_target, sf_play)
                                }).await {
                                    Ok(Ok(true)) => "Finished playing Cloud API TTS audio.".to_string(),
                                    Ok(Ok(false)) => "Stopped playback.".to_string(),
                                    Ok(Err(e)) => format!("Playback error: {e}"),
                                    Err(e) => format!("Playback task error: {e}"),
                                }
                            }
                            Err(e) => format!("Cloud TTS error: {e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_speaking(false); app.set_busy_active(false); app.set_tts_status(msg.into()); }
                        });
                    });
                }
                _ => {
                    let data_dir = b_cb.data_dir.clone();
                    rt_tts.spawn_blocking(move || {
                        let w_play = w_cb.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_play.upgrade() {
                                app.set_tts_status("Speaking locally via Windows SAPI... (click Stop to cancel)".into());
                            }
                        });
                        let msg = match vaani_studio::tts::speak_local_windows_cancellable(&data_dir, &txt, &v_name, rate, 100, sf) {
                            Ok(true) => "Finished speaking locally via Windows SAPI.".to_string(),
                            Ok(false) => "Stopped playback.".to_string(),
                            Err(e) => format!("Local TTS error: {e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_speaking(false); app.set_busy_active(false); app.set_tts_status(msg.into()); }
                        });
                    });
                }
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_tts = Arc::clone(&rt);
        let voices = local_voices.clone();
        ui.on_tts_export_audio(move |text, engine_id, voice_idx, piper_idx, edge_idx, rate, vocal_preset_id| {
            let ext = if vocal_preset_id > 0 { "wav" } else if engine_id == 2 || engine_id == 3 { "mp3" } else { "wav" };
            let Some(dest) = rfd::FileDialog::new().set_file_name(format!("vaani-speech.{ext}")).save_file() else { return; };
            if let Some(app) = w.upgrade() {
                app.set_tts_status("Exporting synthesized audio...".into());
            }
            let txt = text.to_string();
            let v_name = voices.get(voice_idx as usize).cloned().unwrap_or_else(|| "System Default Voice".into());
            let piper_id = vaani_studio::tts::PIPER_VOICE_OPTIONS
                .get(piper_idx as usize)
                .map(|(id, _)| *id)
                .unwrap_or("piper-hi-priyamvada");
            let (edge_code, edge_locale) = vaani_studio::tts::EDGE_NEURAL_VOICES
                .get(edge_idx as usize)
                .map(|(c, loc, _)| (c.to_string(), loc.to_string()))
                .unwrap_or_else(|| ("hi-IN-SwaraNeural".to_string(), "hi-IN".to_string()));
            let w_cb = w.clone();
            let b_cb = Arc::clone(&b);

            match engine_id {
                1 => {
                    let data_dir = b_cb.data_dir.clone();
                    let model_path = find_catalog_item(piper_id)
                        .map(|item| b_cb.model_manager.local_path(item))
                        .filter(|p| p.exists())
                        .or_else(|| b_cb.model_manager.first_installed_by_kind(ModelKind::PiperTts));
                    let sf = std::sync::atomic::AtomicBool::new(false);
                    rt_tts.spawn_blocking(move || {
                        let msg = match model_path {
                            Some(mp) => {
                                let raw_dest = if vocal_preset_id > 0 { data_dir.join("piper_raw_export.wav") } else { dest.clone() };
                                match vaani_studio::tts::synthesize_piper_wav(&data_dir, &txt, &mp, rate, &raw_dest, &sf) {
                                    Ok(_) if vocal_preset_id > 0 => match vaani_studio::audio::master_audio_file_to_wav(&raw_dest, &dest, vaani_studio::audio::VocalPreset::from_id(vocal_preset_id), true) {
                                        Ok(_) => format!("Saved Studio-Mastered Piper WAV to {}", dest.display()),
                                        Err(e) => format!("Mastering error: {e}"),
                                    },
                                Ok(_) => format!("Saved Piper Neural Hindi WAV to {}", dest.display()),
                                    Err(e) => format!("{e}"),
                                }
                            }
                            None => "Download a Piper Hindi voice in Model Manager first.".to_string(),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_status(msg.into()); }
                        });
                    });
                }
                2 => {
                    let sf = Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let d_dir = b_cb.data_dir.clone();
                    rt_tts.spawn(async move {
                        let raw_dest = if vocal_preset_id > 0 { d_dir.join("edge_raw_export.mp3") } else { dest.clone() };
                        let msg = match vaani_studio::tts::synthesize_edge_tts_mp3_async(&txt, &edge_code, &edge_locale, rate, &raw_dest, sf).await {
                            Ok(_) if vocal_preset_id > 0 => {
                                let dest_c = dest.clone();
                                let res_m = tokio::task::spawn_blocking(move || {
                                    vaani_studio::audio::master_audio_file_to_wav(&raw_dest, &dest_c, vaani_studio::audio::VocalPreset::from_id(vocal_preset_id), true)
                                }).await;
                                match res_m {
                                    Ok(Ok(_)) => format!("Saved Studio-Mastered Edge Neural WAV to {}", dest.display()),
                                    _ => format!("Saved raw audio (mastering skipped) to {}", dest.display()),
                                }
                            }
                            Ok(_) => format!("Saved Edge Neural MP3 to {}", dest.display()),
                            Err(e) => format!("{e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_status(msg.into()); }
                        });
                    });
                }
                4 => {
                    let models_dir = b_cb.model_manager.models_dir().to_path_buf();
                    let data_dir = b_cb.data_dir.clone();
                    let (ind_idx, mv_idx) = w_cb.upgrade().map(|a| (a.get_selected_indic_model(), a.get_selected_mithi_voice())).unwrap_or((0, 0));
                    let model_id = vaani_studio::tts::INDIC_TTS_MODELS.get(ind_idx as usize).map(|(id, _)| *id).unwrap_or("mithi-v1-edge").to_string();
                    let voice_nm = vaani_studio::tts::MITHI_VOICE_NAMES.get(mv_idx as usize).copied().unwrap_or("charvi").to_string();
                    rt_tts.spawn_blocking(move || {
                        let raw_dest = if vocal_preset_id > 0 { data_dir.join("indic_raw_export.wav") } else { dest.clone() };
                        let msg = match vaani_studio::tts::synthesize_indic_tts_wav(&models_dir, &model_id, &voice_nm, &txt, &raw_dest) {
                            Ok(_) if vocal_preset_id > 0 => match vaani_studio::audio::master_audio_file_to_wav(&raw_dest, &dest, vaani_studio::audio::VocalPreset::from_id(vocal_preset_id), true) {
                                Ok(_) => format!("Saved Studio-Mastered {model_id} WAV to {}", dest.display()),
                                Err(e) => format!("Mastering error: {e}"),
                            },
                            Ok(_) => format!("Saved offline {model_id} WAV to {}", dest.display()),
                            Err(e) => format!("{e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_busy_active(false); app.set_tts_status(msg.into()); }
                        });
                    });
                }
                3 => {
                    let cfg = b_cb.settings.lock().clone();
                    rt_tts.spawn(async move {
                        let req = vaani_studio::tts::TtsRequest {
                            text: txt, use_cloud_api: true, local_voice: v_name, rate, volume: 100,
                            api_base_url: cfg.api_base_url, api_key: cfg.api_key,
                            api_model: cfg.cloud_tts_model, api_voice: cfg.cloud_tts_voice,
                        };
                        let msg = match vaani_studio::tts::synthesize_cloud_api(&req, &dest).await {
                            Ok(_) => format!("Exported Cloud TTS to {}", dest.display()),
                            Err(e) => format!("Cloud TTS export error: {e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_status(msg.into()); }
                        });
                    });
                }
                _ => {
                    let data_dir = b_cb.data_dir.clone();
                    rt_tts.spawn_blocking(move || {
                        let msg = match vaani_studio::tts::synthesize_local_wav(&data_dir, &txt, &v_name, rate, 100, &dest) {
                            Ok(_) => format!("Exported offline WAV to {}", dest.display()),
                            Err(e) => format!("Local WAV export error: {e}"),
                        };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_tts_status(msg.into()); }
                        });
                    });
                }
            }
        });
    }

    // Media & Clip Studio Callbacks
    {
        let w = ui.as_weak();
        let b_mp = Arc::clone(&backend);
        ui.on_media_pick_file(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio Files", &["wav", "mp3", "flac", "ogg", "m4a"])
                .pick_file()
            {
                let meta = vaani_studio::media::probe_media_and_thumbnail(&path, &b_mp.data_dir);
                if let Some(app) = w.upgrade() {
                    app.set_selected_media_path(path.to_string_lossy().to_string().into());
                    app.set_cutter_audio_name(meta.file_name.into());
                    app.set_cutter_audio_duration(meta.duration_label.into());
                    app.set_cutter_audio_size(meta.size_label.into());
                    app.set_cutter_audio_format(meta.format_label.into());
                    app.set_media_status("Audio loaded! Click Play Audio to listen, or cut / master offline.".into());
                }
            }
        });
    }

    {
        let w = ui.as_weak();
        let rt_m = Arc::clone(&rt);
        ui.on_media_cut_clip(move |s_str, e_str, normalize| {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() {
                app.set_media_status("Please choose an audio file first.".into());
                return;
            }
            let Some(dest) = rfd::FileDialog::new().set_file_name("vaani-clip.wav").save_file() else { return; };
            let start = s_str.parse::<f32>().unwrap_or(0.0);
            let end = e_str.parse::<f32>().unwrap_or(0.0);
            let w_cb = w.clone();
            rt_m.spawn_blocking(move || {
                let msg = match vaani_studio::media::cut_audio_clip(&src, &dest, start, end, normalize) {
                    Ok(dur) => format!("Saved {dur:.1}s trimmed offline clip to {}", dest.display()),
                    Err(e) => format!("Clip cut error: {e}"),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() { app.set_busy_active(false); app.set_media_status(msg.into()); }
                });
            });
        });
    }

    {
        let w = ui.as_weak();
        let rt_m = Arc::clone(&rt);
        ui.on_media_extract_video(move |s_str, e_str| {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() {
                app.set_media_status("Please choose a video file first.".into());
                return;
            }
            let Some(dest) = rfd::FileDialog::new().set_file_name("extracted-audio.wav").save_file() else { return; };
            let start = s_str.parse::<f32>().ok();
            let end = e_str.parse::<f32>().ok();
            let w_cb = w.clone();
            rt_m.spawn_blocking(move || {
                let msg = match vaani_studio::media::extract_audio_from_video(&src, &dest, start, end) {
                    Ok(_) => format!("Extracted audio to {}", dest.display()),
                    Err(e) => format!("{e}"),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() { app.set_busy_active(false); app.set_media_status(msg.into()); }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_m = Arc::clone(&rt);
        ui.on_media_extract_and_transcribe(move |s_str, e_str| {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() {
                app.set_media_status("Please choose a video or audio file first.".into());
                return;
            }
            let cfg = b.settings.lock().clone();
            let engine = match b.ensure_engine_for_language(&cfg.active_language_code) {
                Ok(e) => e,
                Err(err) => {
                    app.set_media_status(SharedString::from(format!("Install TinyASR pack first: {err}")));
                    return;
                }
            };
            let start = s_str.parse::<f32>().ok();
            let end = e_str.parse::<f32>().ok();
            let tmp_wav = b.data_dir.join("media_extract_tmp.wav");
            let w_cb = w.clone();
            let b_cb = Arc::clone(&b);
            app.set_media_status("Extracting audio and transcribing locally via TinyASR...".into());
            rt_m.spawn_blocking(move || {
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                let target_audio = if matches!(ext.as_str(), "mp4" | "mkv" | "mov" | "webm" | "avi") {
                    if let Err(e) = vaani_studio::media::extract_audio_from_video(&src, &tmp_wav, start, end) {
                        let msg = format!("{e}");
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_busy_active(false); app.set_media_status(msg.into()); }
                        });
                        return;
                    }
                    tmp_wav
                } else {
                    src
                };

                let mut lid = if cfg.auto_detect_language { b_cb.try_load_lid() } else { None };
                let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                match transcribe_audio_file_job(&target_audio, &engine, lid.as_mut(), &cfg.active_language_code, cfg.auto_detect_language, &cancel, |_| {}) {
                    Ok(res) => {
                        let text = res.transcript_text.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() {
                                app.set_editor_title(res.file_name.into());
                                app.set_editor_text(text.into());
                                app.set_media_status("Transcription complete! Opened in Transcript Editor.".into());
                                app.set_active_page(3);
                            }
                        });
                    }
                    Err(e) => {
                        let msg = format!("Transcription failed: {e}");
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_busy_active(false); app.set_media_status(msg.into()); }
                        });
                    }
                }
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_c = Arc::clone(&rt);
        ui.on_media_transcribe_cloud(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() {
                app.set_media_status("Please choose an audio file first.".into());
                return;
            }
            let cfg = b.settings.lock().clone();
            let w_cb = w.clone();
            app.set_media_status("Sending audio to configured Cloud/Custom STT API...".into());
            rt_c.spawn(async move {
                let res = vaani_studio::asr::cloud::transcribe_via_cloud_api(
                    &src,
                    &cfg.api_base_url,
                    &cfg.api_key,
                    &cfg.cloud_stt_model,
                    Some(&cfg.active_language_code),
                ).await;
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        match res {
                            Ok(text) => {
                                app.set_editor_title("Cloud API Transcript".into());
                                app.set_editor_text(text.into());
                                app.set_media_status("Cloud STT complete! Opened in Transcript Editor.".into());
                                app.set_active_page(3);
                            }
                            Err(e) => app.set_media_status(SharedString::from(format!("Cloud STT error: {e}"))),
                        }
                    }
                });
            });
        });
    }


    {
        let w = ui.as_weak();
        ui.on_editor_send_to_tts(move |text| {
            if let Some(app) = w.upgrade() {
                app.set_tts_script(text);
                app.set_active_page(11);
            }
        });
    }


    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_w = Arc::clone(&rt);
        ui.on_media_transcribe_whisper(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() { app.set_media_status("Choose an audio file first.".into()); return; }
            let Some(model_path) = b.model_manager.first_installed_by_kind(ModelKind::WhisperCpp) else {
                app.set_media_status("Download a Whisper.cpp model in Model Manager first.".into());
                return;
            };
            let lang = b.settings.lock().active_language_code.clone();
            let data_dir = b.data_dir.clone();
            let w_cb = w.clone();
            app.set_media_status("Converting audio & transcribing offline via Whisper.cpp...".into());
            rt_w.spawn_blocking(move || {
                let res = vaani_studio::asr::whisper_cpp::transcribe_with_whisper_cpp(&data_dir, &model_path, &src, &lang);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        match res {
                            Ok(text) => {
                                app.set_editor_title("Whisper.cpp Transcript".into());
                                app.set_editor_text(text.into());
                                app.set_media_status("Whisper.cpp transcription complete!".into());
                                app.set_active_page(3);
                            }
                            Err(e) => app.set_media_status(SharedString::from(format!("{e}"))),
                        }
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_v = Arc::clone(&rt);
        ui.on_media_transcribe_vosk(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() { app.set_media_status("Choose an audio file first.".into()); return; }
            let Some(model_dir) = b.model_manager.first_installed_by_kind(ModelKind::Vosk) else {
                app.set_media_status("Download Vosk Hindi or Indian English in Model Manager first.".into());
                return;
            };
            let data_dir = b.data_dir.clone();
            let w_cb = w.clone();
            app.set_media_status("Converting audio & transcribing offline via Vosk...".into());
            rt_v.spawn_blocking(move || {
                let res = vaani_studio::asr::vosk_runner::transcribe_with_vosk(&data_dir, &model_dir, &src);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        match res {
                            Ok(text) => {
                                app.set_editor_title("Vosk Offline Transcript".into());
                                app.set_editor_text(text.into());
                                app.set_media_status("Vosk transcription complete!".into());
                                app.set_active_page(3);
                            }
                            Err(e) => app.set_media_status(SharedString::from(format!("{e}"))),
                        }
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_wi = Arc::clone(&rt);
        ui.on_media_install_whisper(move || {
            let b_in = Arc::clone(&b);
            let w_in = w.clone();
            if let Some(app) = w_in.upgrade() {
                app.set_media_status("Downloading official Whisper.cpp Windows engine (0%)...".into());
            }
            rt_wi.spawn(async move {
                let w_prog = w_in.clone();
                let res = vaani_studio::asr::whisper_cpp::install_whisper_windows_engine(&b_in.data_dir, move |p| {
                    let pct = (p * 100.0).round() as u32;
                    let wp = w_prog.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = wp.upgrade() {
                            app.set_media_status(SharedString::from(format!("Downloading Whisper.cpp Windows engine ({pct}%)...")));
                        }
                    });
                })
                .await;
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_in.upgrade() {
                        match res {
                            Ok(_) => {
                                app.set_whisper_engine_installed(true);
                                app.set_media_status("Whisper.cpp Windows engine installed! Ready in Audio Transcription & Media Studio.".into());
                                app.set_stt_notice("Whisper.cpp Windows engine ready! Pick a model below and click Browse Audio Files.".into());
                            }
                            Err(e) => app.set_media_status(SharedString::from(format!("Whisper.cpp install failed: {e}"))),
                        }
                    }
                });
            });
        });
    }

    {
        let w = ui.as_weak();
        let rt_mv = Arc::clone(&rt);
        ui.on_media_master_vocal(move |preset_id, do_trim| {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() {
                app.set_media_status("Choose an audio file first to enhance & master vocals.".into());
                return;
            }
            let Some(dest) = rfd::FileDialog::new().set_file_name("vaani-studio-mastered.wav").save_file() else { return; };
            let preset = vaani_studio::audio::VocalPreset::from_id(preset_id);
            app.set_busy_active(true); app.set_busy_progress(-1.0); app.set_busy_label("Applying Studio Vocal Mastering offline...".into()); app.set_media_status(SharedString::from(format!("Applying {} vocal mastering offline...", preset.label())));
            let w_cb = w.clone();
            rt_mv.spawn_blocking(move || {
                let msg = match vaani_studio::audio::master_audio_file_to_wav(&src, &dest, preset, do_trim) {
                    Ok(dur) => format!("Mastered {dur:.1}s studio vocal ({}) to {}", preset.label(), dest.display()),
                    Err(e) => format!("Vocal mastering error: {e}"),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() { app.set_busy_active(false); app.set_media_status(msg.into()); }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_import_local_model(move || {
            let Some(files) = rfd::FileDialog::new()
                .add_filter("Local AI Speech Models", &["bin", "gguf", "onnx", "json", "tzf", "tpar", "zip"])
                .pick_files()
            else {
                return;
            };
            let models_dir = b.model_manager.models_dir().to_path_buf();
            let mut imported = 0usize;
            for src in files {
                if let Some(fname) = src.file_name() {
                    let dest = models_dir.join(fname);
                    if src.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("zip")).unwrap_or(false) {
                        if vaani_studio::models::manager::extract_zip(&src, &models_dir).is_ok() {
                            imported += 1;
                        }
                    } else if std::fs::copy(&src, &dest).is_ok() {
                        imported += 1;
                    }
                }
            }
            if let Some(app) = w.upgrade() {
                app.set_model_notice(SharedString::from(format!(
                    "Imported {imported} local model file(s) into {} — ready for offline use!",
                    models_dir.display()
                )));
                refresh_all_ui(&app, &b);
            }
        });
    }

    {
        let w = ui.as_weak();
        let rt_vi = Arc::clone(&rt);
        ui.on_install_vosk_engine(move || {
            if let Some(app) = w.upgrade() {
                app.set_stt_notice("Installing Vosk engine via Python pip (please wait ~15–30s)...".into());
                app.set_media_status("Installing Vosk engine via Python pip (please wait ~15–30s)...".into());
            }
            let w_cb = w.clone();
            rt_vi.spawn_blocking(move || {
                let res = vaani_studio::asr::vosk_runner::install_vosk_via_pip();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        match res {
                            Ok(msg) => {
                                app.set_vosk_engine_installed(true);
                                app.set_stt_notice(msg.clone().into());
                                app.set_media_status(msg.into());
                            }
                            Err(e) => {
                                let em = format!("{e}");
                                app.set_stt_notice(em.clone().into());
                                app.set_media_status(em.into());
                            }
                        }
                    }
                });
            });
        });
    }

    // Translate Studio Callbacks (0 = Free Instant Online, 1 = Offline indic-translate-mini, 2 = Offline altslate/indic-chat-mt-small)
    {
        let w = ui.as_weak();
        ui.on_translate_swap(move || {
            if let Some(app) = w.upgrade() {
                let s = app.get_translate_src_lang();
                let t = app.get_translate_tgt_lang();
                app.set_translate_src_lang(t);
                app.set_translate_tgt_lang(s);
                let st = app.get_translate_source();
                let tt = app.get_translate_target();
                if !tt.is_empty() {
                    app.set_translate_source(tt);
                    app.set_translate_target(st);
                }
            }
        });
    }

    {
        let w = ui.as_weak();
        ui.on_translate_copy(move || {
            if let Some(app) = w.upgrade() {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(app.get_translate_target().to_string());
                    app.set_translate_status("Copied translated text to clipboard.".into());
                }
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_tr = Arc::clone(&rt);
        ui.on_translate_now(move |text, engine_id, src_idx, tgt_idx| {
            let txt = text.to_string();
            let src_code = vaani_studio::translate::TRANSLATE_LANGS
                .get(src_idx as usize)
                .map(|(c, _, _)| *c)
                .unwrap_or("en")
                .to_string();
            let tgt_code = vaani_studio::translate::TRANSLATE_LANGS
                .get(tgt_idx as usize)
                .map(|(c, _, _)| *c)
                .unwrap_or("hi")
                .to_string();
            if let Some(app) = w.upgrade() {
                app.set_is_translating(true); app.set_busy_active(true); app.set_busy_progress(-1.0); app.set_busy_label("Translating text...".into());
                app.set_translate_status("Translating...".into());
            }
            let models_dir = b.model_manager.models_dir().to_path_buf();
            let w_cb = w.clone();

            match engine_id {
                1 => {
                    rt_tr.spawn_blocking(move || {
                        let res = vaani_studio::translate::translate_offline_indic_mini(&models_dir, &txt, &src_code, &tgt_code);
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() {
                                app.set_is_translating(false); app.set_busy_active(false);
                                match res {
                                    Ok(out) => {
                                        app.set_translate_target(out.into());
                                        app.set_translate_status("Translated offline via sulabhkatiyar/indic-translate-mini.".into());
                                    }
                                    Err(e) => app.set_translate_status(SharedString::from(format!("{e}"))),
                                }
                            }
                        });
                    });
                }
                2 => {
                    rt_tr.spawn_blocking(move || {
                        let res = vaani_studio::translate::translate_offline_altslate_hinglish(&models_dir, &txt);
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() {
                                app.set_is_translating(false); app.set_busy_active(false);
                                match res {
                                    Ok(out) => {
                                        app.set_translate_target(out.into());
                                        app.set_translate_status("Translated offline via altslate/indic-chat-mt-small (Hinglish -> English).".into());
                                    }
                                    Err(e) => app.set_translate_status(SharedString::from(format!("{e}"))),
                                }
                            }
                        });
                    });
                }
                _ => {
                    rt_tr.spawn(async move {
                        let res = vaani_studio::translate::translate_online_free(&txt, &src_code, &tgt_code).await;
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() {
                                app.set_is_translating(false); app.set_busy_active(false);
                                match res {
                                    Ok(out) => {
                                        app.set_translate_target(out.into());
                                        app.set_translate_status(SharedString::from(format!("Translated ({src_code} -> {tgt_code}) via Free Instant Online.")));
                                    }
                                    Err(e) => app.set_translate_status(SharedString::from(format!("Translation failed: {e}"))),
                                }
                            }
                        });
                    });
                }
            }
        });
    }

    // Video -> Audio Studio (Page 12) + Audio Cutter Playback (Page 14)
    let media_stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let sf = Arc::clone(&media_stop_flag);
        let w = ui.as_weak();
        ui.on_media_stop_playback(move || {
            sf.store(true, Ordering::SeqCst);
            if let Some(app) = w.upgrade() {
                app.set_media_is_playing(false);
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_v = Arc::clone(&rt);
        ui.on_video_pick_file(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Video Files", &["mp4", "mkv", "mov", "webm", "avi", "m4v"])
                .pick_file()
            {
                if let Some(app) = w.upgrade() {
                    app.set_selected_video_path(path.to_string_lossy().to_string().into());
                    app.set_video_status("Loading video thumbnail & duration...".into());
                    app.set_extract_time_label("".into());
                }
                let data_dir = b.data_dir.clone();
                let w_cb = w.clone();
                rt_v.spawn_blocking(move || {
                    let meta = vaani_studio::media::probe_media_and_thumbnail(&path, &data_dir);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w_cb.upgrade() {
                            app.set_video_name(meta.file_name.into());
                            app.set_video_duration(meta.duration_label.into());
                            app.set_video_size(meta.size_label.into());
                            app.set_video_format(meta.format_label.into());
                            if let Some(tp) = meta.thumbnail_path {
                                if let Ok(img) = slint::Image::load_from_path(&tp) {
                                    app.set_video_thumbnail(img);
                                    app.set_has_video_thumbnail(true);
                                }
                            } else {
                                app.set_has_video_thumbnail(false);
                            }
                            app.set_video_status("Video ready! Watch, Listen, Extract FULL Audio, or Transcribe FULL Video below.".into());
                        }
                    });
                });
            }
        });
    }

    {
        let w = ui.as_weak();
        ui.on_video_open_player(move || {
            if let Some(app) = w.upgrade() {
                let p = std::path::PathBuf::from(app.get_selected_video_path().to_string());
                if p.exists() {
                    vaani_studio::media::open_in_system_player(&p);
                } else {
                    app.set_video_status("Choose a video file first.".into());
                }
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_p = Arc::clone(&rt);
        let sf = Arc::clone(&media_stop_flag);
        ui.on_video_play_audio(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_video_path().to_string());
            if !src.exists() { app.set_video_status("Choose a video file first.".into()); return; }
            sf.store(false, Ordering::SeqCst);
            app.set_media_is_playing(true);
            app.set_video_status("Preparing audio preview...".into());
            let tmp_wav = b.data_dir.join("video_listen_preview.wav");
            let w_cb = w.clone();
            let sf_cb = Arc::clone(&sf);
            rt_p.spawn_blocking(move || {
                let res = vaani_studio::media::extract_audio_from_video(&src, &tmp_wav, None, None)
                    .and_then(|_| {
                        let w_pl = w_cb.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_pl.upgrade() { app.set_video_status("Playing video audio... (click Stop Audio to stop)".into()); }
                        });
                        vaani_studio::tts::play_audio_file_cancellable(&tmp_wav, sf_cb)
                    });
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        app.set_media_is_playing(false);
                        if let Err(e) = res { app.set_video_status(SharedString::from(format!("Playback error: {e}"))); }
                        else { app.set_video_status("Playback finished.".into()); }
                    }
                });
            });
        });
    }

    {
        let w = ui.as_weak();
        let rt_p = Arc::clone(&rt);
        let sf = Arc::clone(&media_stop_flag);
        ui.on_cutter_play_audio(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_media_path().to_string());
            if !src.exists() { app.set_media_status("Choose an audio file first.".into()); return; }
            sf.store(false, Ordering::SeqCst);
            app.set_media_is_playing(true);
            app.set_media_status("Playing audio... (click Stop to cancel)".into());
            let w_cb = w.clone();
            let sf_cb = Arc::clone(&sf);
            rt_p.spawn_blocking(move || {
                let res = vaani_studio::tts::play_audio_file_cancellable(&src, sf_cb);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        app.set_media_is_playing(false);
                        if let Err(e) = res { app.set_media_status(SharedString::from(format!("Playback error: {e}"))); }
                        else { app.set_media_status("Playback finished.".into()); }
                    }
                });
            });
        });
    }

    {
        let w = ui.as_weak();
        let rt_ex = Arc::clone(&rt);
        ui.on_video_extract_full(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_video_path().to_string());
            if !src.exists() { app.set_video_status("Choose a video file first.".into()); return; }
            let Some(dest) = rfd::FileDialog::new().set_file_name("extracted-full-audio.wav").save_file() else { return; };
            app.set_busy_active(true); app.set_busy_progress(-1.0); app.set_busy_label("Extracting FULL audio track from video...".into()); app.set_video_status("Extracting FULL audio track from video...".into());
            let w_cb = w.clone();
            rt_ex.spawn_blocking(move || {
                let res = vaani_studio::media::extract_audio_from_video(&src, &dest, None, None);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        match res {
                            Ok(elapsed) => {
                                app.set_busy_active(false);
                                app.set_extract_time_label(SharedString::from(format!("Extracted in {elapsed:.1}s ✓")));
                                app.set_video_status(SharedString::from(format!("Saved FULL audio ({elapsed:.1}s) to {}", dest.display())));
                            }
                            Err(e) => app.set_video_status(SharedString::from(format!("{e}"))),
                        }
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_vt = Arc::clone(&rt);
        ui.on_video_transcribe_full(move |lang_code, engine_id| {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_selected_video_path().to_string());
            if !src.exists() { app.set_video_status("Choose a video file first.".into()); return; }
            let orig_name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Video Transcript".into());
            let lang_s = lang_code.to_string();
            let data_dir = b.data_dir.clone();
            let tmp_wav = data_dir.join("video_full_transcribe.wav");
            let b_cb = Arc::clone(&b);
            let w_cb = w.clone();
            app.set_busy_active(true); app.set_busy_progress(0.25); app.set_busy_label("Step 1/2: Extracting FULL audio from video...".into()); app.set_video_status("Step 1/2: Extracting FULL audio from video (no 30s cutoff)...".into());

            rt_vt.spawn(async move {
                let src_c = src.clone();
                let tmp_c = tmp_wav.clone();
                let ex_res = tokio::task::spawn_blocking(move || {
                    vaani_studio::media::extract_audio_from_video(&src_c, &tmp_c, None, None)
                }).await;

                let elapsed = match ex_res {
                    Ok(Ok(e)) => e,
                    Ok(Err(e)) => {
                        let msg = format!("{e}");
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_video_status(msg.into()); }
                        });
                        return;
                    }
                    Err(e) => {
                        let msg = format!("Extract task error: {e}");
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_cb.upgrade() { app.set_video_status(msg.into()); }
                        });
                        return;
                    }
                };

                let w_mid = w_cb.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_mid.upgrade() {
                        app.set_extract_time_label(SharedString::from(format!("Extracted in {elapsed:.1}s ✓")));
                        app.set_busy_progress(-1.0); app.set_busy_label("Step 2/2: Transcribing FULL video audio...".into()); app.set_video_status("Step 2/2: Transcribing FULL video audio... (please wait)".into());
                    }
                });

                let text_res: anyhow::Result<String> = match engine_id {
                    1 => {
                        let mp = b_cb.model_manager.first_installed_by_kind(ModelKind::WhisperCpp);
                        match mp {
                            Some(model_path) => {
                                let dd = data_dir.clone();
                                let tw = tmp_wav.clone();
                                let ls = lang_s.clone();
                                tokio::task::spawn_blocking(move || {
                                    vaani_studio::asr::whisper_cpp::transcribe_with_whisper_cpp(&dd, &model_path, &tw, &ls)
                                }).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                            }
                            None => Err(anyhow::anyhow!("Download a Whisper.cpp model in Model Manager first.")),
                        }
                    }
                    2 => {
                        let md = b_cb.model_manager.first_installed_by_kind(ModelKind::Vosk);
                        match md {
                            Some(model_dir) => {
                                let dd = data_dir.clone();
                                let tw = tmp_wav.clone();
                                tokio::task::spawn_blocking(move || {
                                    vaani_studio::asr::vosk_runner::transcribe_with_vosk(&dd, &model_dir, &tw)
                                }).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                            }
                            None => Err(anyhow::anyhow!("Download a Vosk model in Model Manager first.")),
                        }
                    }
                    3 => {
                        let cfg = b_cb.settings.lock().clone();
                        vaani_studio::asr::cloud::transcribe_via_cloud_api(
                            &tmp_wav, &cfg.api_base_url, &cfg.api_key, &cfg.cloud_stt_model, Some(&lang_s)
                        ).await
                    }
                    _ => {
                        let b_in = Arc::clone(&b_cb);
                        let tw = tmp_wav.clone();
                        let ls = lang_s.clone();
                        tokio::task::spawn_blocking(move || {
                            let engine = b_in.ensure_engine_for_language(&ls)?;
                            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                            let out = transcribe_audio_file_job(&tw, &engine, None, &ls, false, &cancel, |_| {})?;
                            Ok(out.transcript_text)
                        }).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                    }
                };

                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        match text_res {
                            Ok(text) => {
                                let wc = text.split_whitespace().count();
                                let lang_name = find_language(&lang_s).map(|l| l.name).unwrap_or("Hindi");
                                let _ = b_cb.save_live_record(&text, &[], 0.0, &lang_s);
                                app.set_editor_title(orig_name.into());
                                app.set_editor_text(text.into());
                                app.set_editor_metadata(SharedString::from(format!("Language: {lang_name} • Words: {wc} • Source: Full Video")));
                                app.set_busy_active(false);
                                app.set_video_status(SharedString::from(format!("Full video transcribed ({wc} words)! Opened in Editor.")));
                                app.set_active_page(3);
                                refresh_all_ui(&app, &b_cb);
                            }
                            Err(e) => { app.set_busy_active(false); app.set_video_status(SharedString::from(format!("Transcription failed: {e}"))); },
                        }
                    }
                });
            });
        });
    }


    // Vocal Remover & Stem Splitter Studio (Page 15 — UVR / MDX-Net Offline)
    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_s = Arc::clone(&rt);
        ui.on_sep_pick_file(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Songs & Videos", &["mp3", "wav", "flac", "m4a", "ogg", "mp4", "mkv", "mov", "webm", "avi"])
                .pick_file()
            {
                if let Some(app) = w.upgrade() {
                    app.set_sep_input_path(path.to_string_lossy().to_string().into());
                    app.set_sep_vocals_path("".into());
                    app.set_sep_inst_path("".into());
                    app.set_sep_status("Reading file duration & info...".into());
                }
                let data_dir = b.data_dir.clone();
                let w_cb = w.clone();
                rt_s.spawn_blocking(move || {
                    let meta = vaani_studio::media::probe_media_and_thumbnail(&path, &data_dir);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w_cb.upgrade() {
                            app.set_sep_input_name(meta.file_name.into());
                            app.set_sep_input_duration(meta.duration_label.into());
                            app.set_sep_input_size(meta.size_label.into());
                            app.set_sep_status("File ready! Choose a UVR model above and click 'Remove Music & Extract Clean Vocals'.".into());
                        }
                    });
                });
            }
        });
    }

    {
        let w = ui.as_weak();
        let rt_s = Arc::clone(&rt);
        ui.on_sep_install_engine(move || {
            if let Some(app) = w.upgrade() {
                app.set_busy_active(true);
                app.set_busy_progress(-1.0);
                app.set_busy_label("Installing AI Vocal Separator engine (`audio-separator[cpu]`)... (1-time setup)".into());
                app.set_sep_status("Installing `audio-separator[cpu]` via Python pip... please wait 1–2 minutes.".into());
            }
            let w_cb = w.clone();
            rt_s.spawn_blocking(move || {
                let res = vaani_studio::media::separator::install_separator_engine();
                let installed = vaani_studio::media::separator::is_separator_engine_installed();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        app.set_busy_active(false);
                        app.set_sep_engine_installed(installed);
                        match res {
                            Ok(msg) => app.set_sep_status(msg.into()),
                            Err(e) => app.set_sep_status(SharedString::from(format!("Engine install error: {e}"))),
                        }
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_s = Arc::clone(&rt);
        ui.on_sep_download_model(move |model_idx| {
            let idx = (model_idx.max(0) as usize).min(vaani_studio::media::separator::VOCAL_SEP_MODELS.len() - 1);
            let (cat_id, _fname, label) = vaani_studio::media::separator::VOCAL_SEP_MODELS[idx];
            if let Some(app) = w.upgrade() {
                app.set_busy_active(true);
                app.set_busy_progress(0.02);
                app.set_busy_label(SharedString::from(format!("Downloading {label}...")));
                app.set_sep_status(SharedString::from(format!("Downloading {label}...")));
            }
            let b_dl = Arc::clone(&b);
            let w_dl = w.clone();
            let id_str = cat_id.to_string();
            let label_str = label.to_string();
            rt_s.spawn(async move {
                let w_p = w_dl.clone();
                let l_p = label_str.clone();
                let res = b_dl
                    .model_manager
                    .download_model(&id_str, &b_dl.db, move |pct| {
                        let w_in = w_p.clone();
                        let l_in = l_p.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = w_in.upgrade() {
                                app.set_busy_active(true);
                                app.set_busy_progress(pct);
                                app.set_busy_label(SharedString::from(format!(
                                    "Downloading {l_in}... {:.0}%",
                                    pct * 100.0
                                )));
                            }
                        });
                    })
                    .await;
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_dl.upgrade() {
                        app.set_busy_active(false);
                        match res {
                            Ok(_) => {
                                app.set_sep_status(SharedString::from(format!(
                                    "Downloaded '{label_str}'! Ready for 100% offline vocal separation."
                                )));
                                refresh_all_ui(&app, &b_dl);
                            }
                            Err(e) => {
                                app.set_sep_status(SharedString::from(format!("Download failed: {e}")));
                            }
                        }
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_s = Arc::clone(&rt);
        ui.on_sep_run(move |model_idx, vocals_only| {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_sep_input_path().to_string());
            if !src.exists() {
                app.set_sep_status("Please choose a song or video file first!".into());
                return;
            }
            let idx = (model_idx.max(0) as usize).min(vaani_studio::media::separator::VOCAL_SEP_MODELS.len() - 1);
            let (_cat_id, model_fname, label) = vaani_studio::media::separator::VOCAL_SEP_MODELS[idx];
            app.set_busy_active(true);
            app.set_busy_progress(-1.0);
            app.set_busy_label(SharedString::from(format!(
                "Removing music & extracting clean vocals via {label} (CPU offline)..."
            )));
            app.set_sep_status(SharedString::from(format!(
                "Running {label} offline... this may take 30–120s on CPU depending on song length."
            )));
            let data_dir = b.data_dir.clone();
            let models_dir = b.model_manager.models_dir().to_path_buf();
            let fname_owned = model_fname.to_string();
            let w_cb = w.clone();
            rt_s.spawn_blocking(move || {
                let res = vaani_studio::media::separator::separate_vocals_offline(
                    &data_dir,
                    &models_dir,
                    &src,
                    &fname_owned,
                    vocals_only,
                );
                let installed = vaani_studio::media::separator::is_separator_engine_installed();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        app.set_busy_active(false);
                        app.set_sep_engine_installed(installed);
                        match res {
                            Ok(sr) => {
                                let v_str = sr.vocals_path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                                let i_str = sr.instrumental_path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                                app.set_sep_vocals_path(v_str.clone().into());
                                app.set_sep_inst_path(i_str.into());
                                if v_str.is_empty() {
                                    app.set_sep_status(SharedString::from(format!(
                                        "Separation finished in {:.1}s! Click 'Open Output Folder' to view stems.",
                                        sr.elapsed_secs
                                    )));
                                } else {
                                    app.set_sep_status(SharedString::from(format!(
                                        "Clean human vocals extracted in {:.1}s! Listen or click 'Transcribe Clean Vocals' below.",
                                        sr.elapsed_secs
                                    )));
                                }
                            }
                            Err(e) => {
                                app.set_sep_status(SharedString::from(format!("{e}")));
                            }
                        }
                    }
                });
            });
        });
    }

    {
        let w = ui.as_weak();
        let rt_p = Arc::clone(&rt);
        let sf = Arc::clone(&media_stop_flag);
        ui.on_sep_play_vocals(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_sep_vocals_path().to_string());
            if !src.exists() {
                app.set_sep_status("No clean vocals WAV generated yet.".into());
                return;
            }
            sf.store(false, Ordering::SeqCst);
            app.set_media_is_playing(true);
            app.set_sep_status("Playing extracted clean vocals... (click Stop Vocals to stop)".into());
            let w_cb = w.clone();
            let sf_cb = Arc::clone(&sf);
            rt_p.spawn_blocking(move || {
                let res = vaani_studio::tts::play_audio_file_cancellable(&src, sf_cb);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        app.set_media_is_playing(false);
                        match res {
                            Ok(_) => app.set_sep_status("Playback finished.".into()),
                            Err(e) => app.set_sep_status(SharedString::from(format!("Playback error: {e}"))),
                        }
                    }
                });
            });
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        ui.on_sep_open_folder(move || {
            let out_dir = b.data_dir.join("separated_stems");
            let _ = std::fs::create_dir_all(&out_dir);
            vaani_studio::media::open_in_system_player(&out_dir);
            if let Some(app) = w.upgrade() {
                app.set_sep_status(SharedString::from(format!("Opened folder: {}", out_dir.display())));
            }
        });
    }

    {
        let b = Arc::clone(&backend);
        let w = ui.as_weak();
        let rt_s = Arc::clone(&rt);
        ui.on_sep_transcribe_vocals(move || {
            let Some(app) = w.upgrade() else { return; };
            let src = std::path::PathBuf::from(app.get_sep_vocals_path().to_string());
            if !src.exists() {
                app.set_sep_status("Extract clean vocals first before transcribing!".into());
                return;
            }
            let lang_s = app.get_active_language_code().to_string();
            let orig_name = src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "clean_vocals.wav".into());
            app.set_busy_active(true);
            app.set_busy_progress(-1.0);
            app.set_busy_label("Transcribing clean vocals (no background music)...".into());
            app.set_sep_status("Transcribing clean vocals offline... please wait.".into());

            let b_cb = Arc::clone(&b);
            let w_cb = w.clone();
            rt_s.spawn(async move {
                let text_res: anyhow::Result<String> = if vaani_studio::asr::whisper_cpp::is_whisper_cli_available(&b_cb.data_dir) {
                    if let Some(mp) = b_cb.model_manager.first_installed_by_kind(ModelKind::WhisperCpp) {
                        let dd = b_cb.data_dir.clone();
                        let s_in = src.clone();
                        let ls = lang_s.clone();
                        tokio::task::spawn_blocking(move || {
                            vaani_studio::asr::whisper_cpp::transcribe_with_whisper_cpp(&dd, &mp, &s_in, &ls)
                        }).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                    } else {
                        let b_in = Arc::clone(&b_cb);
                        let s_in = src.clone();
                        let ls = lang_s.clone();
                        tokio::task::spawn_blocking(move || {
                            let engine = b_in.ensure_engine_for_language(&ls)?;
                            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                            let out = transcribe_audio_file_job(&s_in, &engine, None, &ls, false, &cancel, |_| {})?;
                            Ok(out.transcript_text)
                        }).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                    }
                } else {
                    let b_in = Arc::clone(&b_cb);
                    let s_in = src.clone();
                    let ls = lang_s.clone();
                    tokio::task::spawn_blocking(move || {
                        let engine = b_in.ensure_engine_for_language(&ls)?;
                        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                        let out = transcribe_audio_file_job(&s_in, &engine, None, &ls, false, &cancel, |_| {})?;
                        Ok(out.transcript_text)
                    }).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                };

                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = w_cb.upgrade() {
                        app.set_busy_active(false);
                        match text_res {
                            Ok(text) => {
                                let wc = text.split_whitespace().count();
                                let lang_name = find_language(&lang_s).map(|l| l.name).unwrap_or("Hindi");
                                let _ = b_cb.save_live_record(&text, &[], 0.0, &lang_s);
                                app.set_editor_title(orig_name.into());
                                app.set_editor_text(text.into());
                                app.set_editor_metadata(SharedString::from(format!("Language: {lang_name} • Words: {wc} • Source: Clean Vocals")));
                                app.set_sep_status(SharedString::from(format!("Transcribed clean vocals ({wc} words)! Opened in Editor.")));
                                app.set_active_page(3);
                                refresh_all_ui(&app, &b_cb);
                            }
                            Err(e) => {
                                app.set_sep_status(SharedString::from(format!("Transcription failed: {e}")));
                            }
                        }
                    }
                });
            });
        });
    }

    info!("Vaani Studio v0.18.1 UI started");
    ui.run()?;

    if let Some(mut worker) = backend.live_worker.lock().take() {
        worker.stop();
    }
    Ok(())
}

fn open_record_in_editor(b: &Arc<AppBackend>, w: &slint::Weak<AppWindow>, id: &str) {
    if let Ok(Some(rec)) = b.db.get_transcription(id) {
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
}

fn update_model_row_progress(
    weak: &slint::Weak<AppWindow>,
    model_id: &str,
    downloading: bool,
    progress: f32,
    status: &str,
) {
    let w = weak.clone();
    let id = model_id.to_string();
    let st = status.to_string();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = w.upgrade() {
            let model = app.get_model_entries();
            let mut items: Vec<ModelEntry> = (0..model.row_count())
                .filter_map(|i| model.row_data(i))
                .collect();
            for item in &mut items {
                if item.id.as_str() == id {
                    item.downloading = downloading;
                    item.progress = progress;
                    item.status_text = st.clone().into();
                }
            }
            app.set_model_entries(ModelRc::from(Rc::new(VecModel::from(items))));
        }
    });
}

fn update_audio_job_row(
    weak: &slint::Weak<AppWindow>,
    idx: usize,
    duration_label: Option<String>,
    status: &str,
    progress: f32,
) {
    let w = weak.clone();
    let st = status.to_string();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = w.upgrade() {
            let model = app.get_audio_jobs();
            let mut items: Vec<AudioJobRow> = (0..model.row_count())
                .filter_map(|i| model.row_data(i))
                .collect();
            if let Some(row) = items.get_mut(idx) {
                row.status = st.into();
                row.progress = progress;
                if let Some(dur) = duration_label {
                    row.duration_label = dur.into();
                }
            }
            app.set_audio_jobs(ModelRc::from(Rc::new(VecModel::from(items))));
        }
    });
}

fn refresh_all_ui(ui: &AppWindow, backend: &AppBackend) {
    let cfg = backend.settings.lock().clone();
    let stats = backend.db.dashboard_stats().unwrap_or_default();

    let lang_name = find_language(&cfg.active_language_code)
        .map(|l| l.name)
        .unwrap_or("Hindi");
    ui.set_active_language_name(lang_name.into());
    ui.set_active_language_code(cfg.active_language_code.clone().into());
    ui.set_language_mode_badge(if cfg.auto_detect_language { "Auto Detect" } else { "Manual" }.into());
    ui.set_auto_detect_language(cfg.auto_detect_language);
    ui.set_worker_threads(cfg.worker_threads as i32);
    ui.set_beam_width(cfg.beam_width as i32);
    ui.set_low_cpu_mode(cfg.low_cpu_mode);
    ui.set_start_with_windows(cfg.start_with_windows);
    ui.set_minimize_to_tray(cfg.minimize_to_tray);
    ui.set_enable_paragraphing(cfg.enable_paragraphing);

    ui.set_total_transcriptions_text(SharedString::from(stats.total_transcriptions.to_string()));
    ui.set_audio_processed_text(SharedString::from(AppBackend::format_bytes(
        stats.total_audio_bytes.max(0) as u64,
    )));
    ui.set_avg_speed_text(SharedString::from(match stats.avg_wpm {
        Some(wpm) if wpm > 0.0 => format!("{wpm:.1} WPM"),
        _ => "— WPM".to_string(),
    }));

    ui.set_model_ready(backend.active_engine.lock().is_some());
    ui.set_piper_engine_installed(vaani_studio::tts::find_piper_executable(&backend.data_dir).is_some());
    let hw = vaani_studio::hardware::HardwareSpec::detect();
    ui.set_hardware_summary(hw.summary_banner().into());
    ui.set_whisper_engine_installed(vaani_studio::asr::whisper_cpp::is_whisper_cli_available(&backend.data_dir));
    ui.set_vosk_engine_installed(vaani_studio::asr::vosk_runner::is_vosk_available());
    ui.set_indic_mini_installed(backend.model_manager.is_installed("indic-translate-mini"));
    ui.set_altslate_mt_installed(backend.model_manager.is_installed("indic-chat-mt-small"));
    if let Some(pv) = official_model_catalog().iter().find(|m| m.kind == ModelKind::PiperTts && backend.model_manager.is_installed(m.id)) {
        ui.set_active_piper_voice(pv.display_name.into());
    }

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
                spec_line: m.spec_summary().into(),
                category: m.kind.category_tag().into(),
                compat_label: hw.evaluate_model(m.id).label().into(),
                compat_level: hw.evaluate_model(m.id).code(),
                installed,
                active: installed && m.id == active_pack,
                downloading: false,
                progress: if installed { 1.0 } else { 0.0 },
                status_text: if installed { "Installed locally" } else { "Not downloaded" }.into(),
                required_core: m.required_core,
                source_url: m.source_url.into(),
            }
        })
        .collect();
    ui.set_model_entries(ModelRc::from(Rc::new(VecModel::from(models))));
    ui.set_storage_usage_label(SharedString::from(format!(
        "{} used",
        AppBackend::format_bytes(backend.model_manager.total_storage_bytes())
    )));

    let all_rows = backend.db.search_transcriptions("", 100).unwrap_or_default();
    let recent: Vec<_> = all_rows.iter().take(3).cloned().collect();
    ui.set_recent_history(records_to_history_model(&recent));
    ui.set_history_items(records_to_history_model(&all_rows));

    let raw_devices = AppBackend::list_devices();
    let selected_dev = cfg
        .preferred_mic_name
        .as_deref()
        .and_then(|name| raw_devices.iter().find(|d| d.name == name))
        .or_else(|| raw_devices.iter().find(|d| d.is_default))
        .or_else(|| raw_devices.first());
    if let Some(d) = selected_dev {
        ui.set_active_device_id(d.id.clone().into());
        ui.set_active_device_name(d.name.clone().into());
    }

    let devices: Vec<AudioDeviceItem> = raw_devices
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
