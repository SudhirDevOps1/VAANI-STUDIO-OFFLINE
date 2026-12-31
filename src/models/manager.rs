use chrono::Utc;
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tracing::info;

use crate::database::{Database, InstalledModelRecord};
use crate::models::catalog::{ModelCatalogItem, ModelKind, find_catalog_item, official_model_catalog};

/// Manages local TinyASR model storage, explicit user-initiated downloads,
/// gzip decompression, corruption verification, and removal.
pub struct ModelManager {
    models_dir: PathBuf,
}

impl ModelManager {
    pub fn new(models_dir: PathBuf) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&models_dir)?;
        Ok(Self { models_dir })
    }

    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    pub fn local_path(&self, item: &ModelCatalogItem) -> PathBuf {
        self.models_dir.join(item.local_filename)
    }

    pub fn vad_path(&self) -> PathBuf {
        self.models_dir.join("silero_vad.onnx")
    }

    pub fn tinylid_path(&self) -> PathBuf {
        self.models_dir.join("tinylid.bin")
    }

    pub fn tinypar_path(&self) -> PathBuf {
        self.models_dir.join("tinypar.tpar")
    }

    pub fn is_installed(&self, model_id: &str) -> bool {
        find_catalog_item(model_id)
            .map(|c| self.local_path(c).exists())
            .unwrap_or(false)
    }

    /// Total bytes consumed by installed models on disk.
    pub fn total_storage_bytes(&self) -> u64 {
        official_model_catalog()
            .iter()
            .filter_map(|c| std::fs::metadata(self.local_path(c)).ok())
            .map(|m| m.len())
            .sum()
    }

    /// Explicitly download a single model pack on user consent, decompress `.gz`,
    /// verify integrity, and register it in SQLite.
    pub async fn download_model<F>(
        &self,
        model_id: &str,
        db: &Database,
        mut on_progress: F,
    ) -> anyhow::Result<InstalledModelRecord>
    where
        F: FnMut(f32),
    {
        let item = find_catalog_item(model_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown TinyASR model ID: {model_id}"))?;

        let url = item.download_url();
        info!(model_id, url = %url, "Starting explicit user-initiated model download");

        let client = reqwest::Client::builder()
            .user_agent("VaaniStudio/0.1.0")
            .build()?;
        let resp = client.get(&url).send().await?.error_for_status()?;
        let total = resp.content_length().unwrap_or(0);

        let tmp_gz = self.models_dir.join(format!("{}.part", item.remote_filename));
        let mut gz_file = File::create(&tmp_gz)?;
        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;

        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            gz_file.write_all(&bytes)?;
            downloaded += bytes.len() as u64;
            if total > 0 {
                on_progress((downloaded as f32 / total as f32).min(0.90));
            }
        }
        gz_file.flush()?;
        drop(gz_file);

        // Decompress .gz into uncompressed runtime file required by tinyasr
        let target_path = self.local_path(item);
        let tmp_out = self.models_dir.join(format!("{}.tmp", item.local_filename));
        let sha256 = decompress_and_hash(&tmp_gz, &tmp_out)?;
        let _ = std::fs::remove_file(&tmp_gz);
        std::fs::rename(&tmp_out, &target_path)?;

        let size_bytes = std::fs::metadata(&target_path)?.len() as i64;
        let verified = self.verify_model_file(item)?;

        let record = InstalledModelRecord {
            id: item.id.to_string(),
            filename: item.local_filename.to_string(),
            local_path: target_path.to_string_lossy().to_string(),
            size_bytes,
            sha256,
            languages_csv: item.languages_label.to_string(),
            is_active: false,
            verified,
            installed_at: Utc::now().to_rfc3339(),
        };
        db.upsert_installed_model(&record)?;
        on_progress(1.0);
        Ok(record)
    }

    /// Detect corrupted or truncated model files using header & TinyASR loader checks.
    pub fn verify_model_file(&self, item: &ModelCatalogItem) -> anyhow::Result<bool> {
        let path = self.local_path(item);
        if !path.exists() {
            return Ok(false);
        }
        let meta = std::fs::metadata(&path)?;
        if meta.len() < 1024 {
            return Ok(false);
        }

        let mut head = [0u8; 16];
        File::open(&path)?.read_exact(&mut head)?;
        // Reject accidentally un-decompressed gzip files (magic 0x1F 0x8B)
        if head[0] == 0x1F && head[1] == 0x8B {
            return Ok(false);
        }

        match item.kind {
            ModelKind::AsrPack => {
                // If Silero VAD is installed, validate full TinyASR load
                if self.vad_path().exists() {
                    Ok(tinyasr::Models::load_file(&path, &self.vad_path()).is_ok())
                } else {
                    Ok(&head[0..3] == b"TZF")
                }
            }
            ModelKind::Vad => {
                let bytes = std::fs::read(&path)?;
                Ok(tinyasr::Vad::from_onnx(&bytes).is_ok())
            }
            ModelKind::Lid => {
                let bytes = std::fs::read(&path)?;
                Ok(tinyasr::lid::Model::from_bytes(&bytes).is_ok())
            }
            ModelKind::Paragraph => Ok(&head[0..4] == b"TPAR"),
        }
    }

    /// Remove an installed model from disk and SQLite.
    pub fn remove_model(&self, model_id: &str, db: &Database) -> anyhow::Result<()> {
        if let Some(item) = find_catalog_item(model_id) {
            let path = self.local_path(item);
            if path.exists() {
                std::fs::remove_file(path)?;
            }
        }
        db.remove_installed_model(model_id)?;
        Ok(())
    }
}

fn decompress_and_hash(gz_path: &Path, out_path: &Path) -> anyhow::Result<String> {
    let gz_file = File::open(gz_path)?;
    let mut decoder = GzDecoder::new(gz_file);
    let mut out = File::create(out_path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];

    loop {
        let n = decoder.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
    }
    out.flush()?;
    Ok(hex::encode(hasher.finalize()))
}
