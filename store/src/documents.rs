//! Binary uploads stay inside the store boundary, together with their metadata.
use super::{Db, Fault, Repository, bad, required, valid_key};
use anyhow::{Result, ensure};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use common::{CardKey, DOCUMENT_MAX_BYTES, DocumentUpload};
use serde_json::{Value, json};

pub fn router() -> Router<Db> {
    Router::new()
        .route("/files", post(upload))
        .route("/files/{document}", get(download))
        .route(
            "/registry/files/{document}",
            get(registry_download).post(registry_upload),
        )
        .layer(DefaultBodyLimit::max(DOCUMENT_MAX_BYTES))
}

pub fn save(repo: &mut dyn Repository, meta: DocumentUpload, content: Vec<u8>) -> Result<Value> {
    ensure!(
        valid_key(&meta.profile) && valid_key(&meta.id),
        bad("Нужны профиль и закупка")
    );
    ensure!(
        required(&meta.filename, 255)
            && !meta
                .filename
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\')),
        bad("Проверьте название файла: до 255 символов без путей и управляющих символов")
    );
    ensure!(!content.is_empty(), bad("Выберите непустой файл"));
    ensure!(
        content.len() <= DOCUMENT_MAX_BYTES,
        bad("Размер документа не должен превышать 20 МБ")
    );
    repo.save_document(meta, content)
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

async fn upload(State(db): State<Db>, Query(meta): Query<DocumentUpload>, body: Bytes) -> Response {
    let result = tokio::task::spawn_blocking(move || {
        let mut repo = db.lock().map_err(|_| anyhow::anyhow!("storage lock"))?;
        save(repo.as_mut(), meta, body.to_vec())
    })
    .await;
    match result {
        Ok(Ok(value)) => (StatusCode::CREATED, Json(value)).into_response(),
        Ok(Err(error)) => failure(error),
        Err(error) => failure(error.into()),
    }
}

async fn download(
    State(db): State<Db>,
    Path(document): Path<i64>,
    Query(key): Query<CardKey>,
) -> Response {
    if document <= 0 || !valid_key(&key.profile) || !valid_key(&key.id) {
        return failure(bad("Неверный идентификатор документа или закупки").into());
    }
    let result = tokio::task::spawn_blocking(move || {
        let repo = db.lock().map_err(|_| anyhow::anyhow!("storage lock"))?;
        repo.document(key, document)
    })
    .await;
    attachment(
        document,
        result.map_err(anyhow::Error::from).and_then(|r| r),
    )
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
    attachment(job, result.map_err(anyhow::Error::from).and_then(|r| r))
}

fn attachment(document: i64, result: Result<(String, Vec<u8>)>) -> Response {
    match result {
        Ok((filename, bytes)) => {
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
                    format!(
                        "attachment; filename=\"document-{document}\"; filename*=UTF-8''{encoded}"
                    ),
                )
                .header(header::CONTENT_LENGTH, bytes.len())
                .header(header::CACHE_CONTROL, "no-store")
                .header("x-content-type-options", "nosniff")
                .body(Body::from(bytes))
                .unwrap()
        }
        Err(error) => failure(error),
    }
}
