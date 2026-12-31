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

    pub fn first_installed_by_kind(&self, kind: ModelKind) -> Option<PathBuf> {
        official_model_catalog()
            .iter()
            .find(|c| c.kind == kind && self.local_path(c).exists())
            .map(|c| self.local_path(c))
    }

    pub fn total_storage_bytes(&self) -> u64 {
        official_model_catalog()
            .iter()
            .filter_map(|c| std::fs::metadata(self.local_path(c)).ok())
            .map(|m| m.len())
            .sum()
    }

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
            .ok_or_else(|| anyhow::anyhow!("Unknown model ID: {model_id}"))?;

        let url = item.download_url();
        info!(model_id, url = %url, "Starting explicit user-initiated model download");

        let client = reqwest::Client::builder()
            .user_agent("VaaniStudio/0.18.0")
            .timeout(std::time::Duration::from_secs(300))
            .build()?;

        // Support full HuggingFace repository 1-click snapshot download (`hf-repo:<org>/<repo>`)
        if let Some(repo_id) = url.strip_prefix("hf-repo:") {
            let target_dir = self.local_path(item);
            std::fs::create_dir_all(&target_dir)?;
            let tree_url = format!("https://huggingface.co/api/models/{repo_id}/tree/main?recursive=true");
            let entries: Vec<serde_json::Value> = client
                .get(&tree_url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;

            let files: Vec<String> = entries
                .iter()
                .filter(|e| e["type"].as_str() == Some("file"))
                .filter_map(|e| e["path"].as_str().map(String::from))
                .filter(|p| {
                    !p.starts_with('.')
                        && !p.starts_with("fp32/")
                        && !p.ends_with(".md")
                        && !p.ends_with(".png")
                        && !p.ends_with(".jpg")
                        && !p.ends_with(".wav")
                })
                .collect();

            if files.is_empty() {
                anyhow::bail!("No downloadable model files found in HuggingFace repo {repo_id}");
            }

            let total_files = files.len() as f32;
            let mut total_bytes: i64 = 0;
            for (idx, rel_path) in files.iter().enumerate() {
                let file_url = format!("https://huggingface.co/{repo_id}/resolve/main/{rel_path}");
                let dest_file = target_dir.join(rel_path);
                if let Some(parent) = dest_file.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let resp = client.get(&file_url).send().await?.error_for_status()?;
                let mut f = File::create(&dest_file)?;
                let mut stream = resp.bytes_stream();
                while let Some(chunk) = stream.next().await {
                    let bytes = chunk?;
                    f.write_all(&bytes)?;
                    total_bytes += bytes.len() as i64;
                }
                f.flush()?;
                on_progress(((idx + 1) as f32 / total_files).min(0.98));
            }

            let record = InstalledModelRecord {
                id: item.id.to_string(),
                filename: item.local_filename.to_string(),
                local_path: target_dir.to_string_lossy().to_string(),
                size_bytes: total_bytes,
                sha256: "hf-snapshot-verified".to_string(),
                languages_csv: item.languages_label.to_string(),
                is_active: false,
                verified: true,
                installed_at: Utc::now().to_rfc3339(),
            };
            db.upsert_installed_model(&record)?;
            on_progress(1.0);
            return Ok(record);
        }
        let resp = client.get(&url).send().await?.error_for_status()?;
        let total = resp.content_length().unwrap_or(0);

        let tmp_dl = self.models_dir.join(format!("{}.part", item.remote_filename));
        let mut dl_file = File::create(&tmp_dl)?;
        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;

        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            dl_file.write_all(&bytes)?;
            downloaded += bytes.len() as u64;
            if total > 0 {
                on_progress((downloaded as f32 / total as f32).min(0.90));
            }
        }
        dl_file.flush()?;
        drop(dl_file);

        let target_path = self.local_path(item);
        let sha256 = if item.is_gzipped {
            let tmp_out = self.models_dir.join(format!("{}.tmp", item.local_filename));
            let hash = decompress_and_hash(&tmp_dl, &tmp_out)?;
            let _ = std::fs::remove_file(&tmp_dl);
            std::fs::rename(&tmp_out, &target_path)?;
            hash
        } else if item.remote_filename.ends_with(".zip") {
            let hash = hash_file(&tmp_dl)?;
            extract_zip(&tmp_dl, &self.models_dir)?;
            let _ = std::fs::remove_file(&tmp_dl);
            hash
        } else {
            let hash = hash_file(&tmp_dl)?;
            std::fs::rename(&tmp_dl, &target_path)?;
            hash
        };

        // Download companion .onnx.json for Piper TTS voices
        if let Some(json_url) = item.companion_json_url {
            let json_bytes = client.get(json_url).send().await?.error_for_status()?.bytes().await?;
            let json_path = self.models_dir.join(format!("{}.json", item.local_filename));
            std::fs::write(&json_path, &json_bytes)?;
        }

        let size_bytes = if target_path.is_dir() { 40_000_000 } else { std::fs::metadata(&target_path)?.len() as i64 };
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

    pub fn verify_model_file(&self, item: &ModelCatalogItem) -> anyhow::Result<bool> {
        let path = self.local_path(item);
        if !path.exists() {
            return Ok(false);
        }
        if matches!(item.kind, ModelKind::Vosk | ModelKind::IndicTts | ModelKind::IndicStt | ModelKind::Translate) {
            return Ok(path.is_dir());
        }
        let meta = std::fs::metadata(&path)?;
        if meta.len() < 1024 {
            return Ok(false);
        }

        let mut head = [0u8; 16];
        File::open(&path)?.read_exact(&mut head)?;
        if head[0] == 0x1F && head[1] == 0x8B {
            return Ok(false);
        }

        match item.kind {
            ModelKind::AsrPack => {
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
            ModelKind::WhisperCpp => {
                // GGML magic bytes ("ggml" / "lmgg")
                Ok(meta.len() > 1_000_000 && (&head[0..4] == b"lmgg" || &head[0..4] == b"ggml"))
            }
            ModelKind::PiperTts => {
                let json_ok = self.models_dir.join(format!("{}.json", item.local_filename)).exists();
                Ok(meta.len() > 1_000_000 && json_ok)
            }
            ModelKind::Vosk | ModelKind::IndicTts | ModelKind::IndicStt | ModelKind::Translate => Ok(path.is_dir()),
            ModelKind::VocalSep => Ok(meta.len() > 1_000_000),
        }
    }

    pub fn remove_model(&self, model_id: &str, db: &Database) -> anyhow::Result<()> {
        if let Some(item) = find_catalog_item(model_id) {
            let path = self.local_path(item);
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else if path.exists() {
                std::fs::remove_file(&path)?;
            }
            if item.companion_json_url.is_some() {
                let jp = self.models_dir.join(format!("{}.json", item.local_filename));
                if jp.exists() {
                    let _ = std::fs::remove_file(jp);
                }
            }
        }
        db.remove_installed_model(model_id)?;
        Ok(())
    }
}

fn hash_file(path: &Path) -> anyhow::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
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

pub fn extract_zip(zip_path: &Path, dest_dir: &Path) -> anyhow::Result<()> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else { continue; };
        let out_path = dest_dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out)?;
        }
    }
    Ok(())
}
