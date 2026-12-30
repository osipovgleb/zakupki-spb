//! Stream local documents through the store. The database owns their metadata.
use super::{Db, Fault, bad, required, valid_key};
use anyhow::{Result, ensure};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use common::{
    CardKey, DOCUMENT_MAX_BYTES, DocumentUpload, Documents, LOCAL_DOCUMENT_MAX_BYTES, runtime,
};
use futures_util::{StreamExt, stream};
use serde_json::json;
use std::{
    collections::HashSet,
    fs,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path as FsPath, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncWriteExt, BufWriter},
};

pub const FILE_DIRECTORY: &str = "Documents";
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq)]
pub enum DocumentData {
    Inline(Vec<u8>),
    Disk { key: String, size: u64 },
}

impl DocumentData {
    pub fn size(&self) -> u64 {
        match self {
            Self::Inline(bytes) => bytes.len() as u64,
            Self::Disk { size, .. } => *size,
        }
    }
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/files", post(upload))
        .route("/files/{document}", get(download))
        .route(
            "/registry/files/{document}",
            get(registry_download)
                .post(registry_upload)
                .layer(DefaultBodyLimit::max(DOCUMENT_MAX_BYTES)),
        )
}

pub fn scope(profile: Option<&str>, purchase: Option<&str>) -> Result<()> {
    ensure!(
        matches!((profile, purchase), (None, None))
            || profile.is_some_and(valid_key) && purchase.is_some_and(valid_key),
        bad("Выберите закупку и её поставщика")
    );
    Ok(())
}

fn validate(meta: &DocumentUpload) -> Result<()> {
    scope(meta.profile.as_deref(), meta.id.as_deref())?;
    ensure!(
        required(&meta.filename, 255)
            && !meta
                .filename
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\')),
        bad("Проверьте название файла: до 255 символов без путей и управляющих символов")
    );
    Ok(())
}

#[cfg(test)]
pub fn save(
    repo: &mut dyn super::Repository,
    meta: DocumentUpload,
    content: Vec<u8>,
) -> Result<serde_json::Value> {
    validate(&meta)?;
    ensure!(!content.is_empty(), bad("Выберите непустой файл"));
    repo.save_document(meta, DocumentData::Inline(content))
}

fn failure(error: anyhow::Error) -> Response {
    let status = match error.downcast_ref::<Fault>() {
        Some(Fault::Missing | Fault::MissingDocument) => StatusCode::NOT_FOUND,
        Some(Fault::Conflict) => StatusCode::CONFLICT,
        Some(Fault::Input(_)) => StatusCode::BAD_REQUEST,
        None => StatusCode::INTERNAL_SERVER_ERROR,
    };
    let message = if error.is::<Fault>() {
        error.to_string()
    } else {
        "Не удалось прочитать или сохранить документ".into()
    };
    (status, Json(json!({"error":message}))).into_response()
}

fn too_large() -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(json!({"error":"Размер документа не должен превышать 1 ГиБ"})),
    )
        .into_response()
}

pub fn is_storage_key(key: &str) -> bool {
    key.starts_with("file-") && valid_key(key)
}

pub fn discard_incomplete_uploads(db: &rusqlite::Connection, directory: &FsPath) -> Result<()> {
    if !directory.try_exists()? {
        return Ok(());
    }
    let mut stmt =
        db.prepare("SELECT storage_key FROM contract_documents WHERE storage_key IS NOT NULL")?;
    let stored = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| is_storage_key(name) && !stored.contains(name))
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

struct PendingFile {
    path: PathBuf,
    keep: bool,
}

impl Drop for PendingFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn start_file(directory: &FsPath) -> Result<(PendingFile, File, String)> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let key = format!(
        "file-{}-{now}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let path = directory.join(&key);
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    Ok((PendingFile { path, keep: false }, File::from_std(file), key))
}

async fn upload(
    State(db): State<Db>,
    Query(meta): Query<DocumentUpload>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(error) = validate(&meta) {
        return failure(error);
    }
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|n| n > LOCAL_DOCUMENT_MAX_BYTES)
    {
        return too_large();
    }
    let result = async {
        let directory = runtime::data_dir()?.join(FILE_DIRECTORY);
        let (pending, file, key) = start_file(&directory)?;
        let mut file = BufWriter::with_capacity(256 * 1024, file);
        let mut stream = body.into_data_stream();
        let mut size = 0;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            size += chunk.len() as u64;
            if size > LOCAL_DOCUMENT_MAX_BYTES {
                return Ok(too_large());
            }
            file.write_all(&chunk).await?;
        }
        ensure!(size != 0, bad("Выберите непустой файл"));
        file.flush().await?;
        file.get_ref().sync_all().await?;
        drop(file);
        let value = tokio::task::spawn_blocking(move || {
            let mut pending = pending;
            fs::File::open(directory)?.sync_all()?;
            let mut repo = db.lock().map_err(|_| anyhow::anyhow!("storage lock"))?;
            let item = repo.save_document(meta, DocumentData::Disk { key, size })?;
            pending.keep = true;
            Ok::<_, anyhow::Error>(item)
        })
        .await??;
        Ok::<_, anyhow::Error>((StatusCode::CREATED, Json(value)).into_response())
    }
    .await;
    result.unwrap_or_else(failure)
}

async fn download(
    State(db): State<Db>,
    Path(document): Path<i64>,
    Query(q): Query<Documents>,
) -> Response {
    let result = async {
        ensure!(document > 0, bad("Неверный идентификатор документа"));
        scope(q.profile.as_deref(), q.id.as_deref())?;
        let key = q
            .profile
            .zip(q.id)
            .map(|(profile, id)| CardKey { profile, id });
        let (filename, data) = tokio::task::spawn_blocking(move || {
            let repo = db.lock().map_err(|_| anyhow::anyhow!("storage lock"))?;
            repo.document(key, document)
        })
        .await??;
        let size = data.size();
        let body = match data {
            DocumentData::Inline(bytes) => Body::from(bytes),
            DocumentData::Disk { key, .. } => {
                ensure!(is_storage_key(&key), "Неверный путь к файлу");
                let file = File::open(runtime::data_dir()?.join(FILE_DIRECTORY).join(key)).await?;
                ensure!(
                    file.metadata().await?.len() == size,
                    "Неверный размер файла"
                );
                Body::from_stream(stream::try_unfold(file, |mut file| async {
                    let mut bytes = vec![0; 64 * 1024];
                    let n = file.read(&mut bytes).await?;
                    bytes.truncate(n);
                    Ok::<_, std::io::Error>((n != 0).then_some((bytes, file)))
                }))
            }
        };
        Ok(attachment(document, filename, size, body))
    }
    .await;
    result.unwrap_or_else(failure)
}

async fn registry_upload(State(db): State<Db>, Path(job): Path<i64>, body: Bytes) -> Response {
    let result = tokio::task::spawn_blocking(move || {
        let mut repo = db.lock().map_err(|_| anyhow::anyhow!("storage lock"))?;
        repo.registry_file(job, body.to_vec())
    })
    .await;
    match result {
        Ok(Ok(())) => StatusCode::CREATED.into_response(),
        Ok(Err(e)) => failure(e),
        Err(e) => failure(e.into()),
    }
}

async fn registry_download(State(db): State<Db>, Path(job): Path<i64>) -> Response {
    let result = tokio::task::spawn_blocking(move || {
        let repo = db.lock().map_err(|_| anyhow::anyhow!("storage lock"))?;
        repo.read_registry_file(job)
    })
    .await;
    match result
        .map_err(anyhow::Error::from)
        .and_then(|result| result)
    {
        Ok((filename, bytes)) => attachment(job, filename, bytes.len() as u64, Body::from(bytes)),
        Err(error) => failure(error),
    }
}

fn attachment(document: i64, filename: String, size: u64, body: Body) -> Response {
    let encoded: String = filename
        .replace(['/', '\\'], "_")
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"document-{document}\"; filename*=UTF-8''{encoded}"),
        )
        .header(header::CONTENT_LENGTH, size)
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-content-type-options", "nosniff")
        .body(body)
        .unwrap()
}
