//! Contract vault: metadata through MCP, binary files through the store service.
use crate::{Gateway, STORE, authenticated, workspace};
use anyhow::{Context, ensure};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use common::{CardKey, DOCUMENT_MAX_BYTES, DocumentUpload, Documents};
use serde_json::{Value, json};

pub fn router(gateway: Gateway) -> Router {
    Router::new()
        .route("/contracts/list", get(list))
        .route("/contracts/upload", post(upload))
        .route("/contracts/file/{document}", get(download))
        .route("/registry/files/{document}", get(registry_download))
        .route(
            "/workspace/documents.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("documents.js"),
                )
            }),
        )
        .layer(DefaultBodyLimit::max(DOCUMENT_MAX_BYTES))
        .layer(middleware::from_fn(workspace::local))
        .with_state(gateway)
}

async fn list(State(g): State<Gateway>, Query(q): Query<Documents>) -> Response {
    match g.post(STORE, "documents", q).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => json_error(error),
    }
}

fn json_error(error: anyhow::Error) -> Response {
    let message = error.to_string();
    let status = if message.starts_with("404:") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(json!({"error":message}))).into_response()
}

async fn upload(
    State(g): State<Gateway>,
    Query(meta): Query<DocumentUpload>,
    body: Bytes,
) -> Response {
    let result = async {
        ensure!(!body.is_empty(), "Выберите непустой файл");
        // Explicitly confirm the profile and purchase before writing any bytes.
        g.post(STORE, "profile_get", json!({"profile":meta.profile}))
            .await?;
        g.post(
            STORE,
            "card_history",
            json!({"profile":meta.profile,"id":meta.id}),
        )
        .await?;
        let response = authenticated(g.client.post(format!("{STORE}/files")))?
            .query(&meta)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(body)
            .send()
            .await?;
        let status = response.status();
        let value: Value = response
            .json()
            .await
            .context("Хранилище не вернуло ответ")?;
        ensure!(
            status.is_success(),
            "{}: {}",
            status.as_u16(),
            value["error"]
                .as_str()
                .unwrap_or("Не удалось сохранить документ")
        );
        Ok::<_, anyhow::Error>(value)
    }
    .await;
    match result {
        Ok(value) => (StatusCode::CREATED, Json(value)).into_response(),
        Err(error) => json_error(error),
    }
}

async fn download(
    State(g): State<Gateway>,
    Path(document): Path<i64>,
    Query(key): Query<CardKey>,
) -> Response {
    serve_file(authenticated(
        g.client
            .get(format!("{STORE}/files/{document}"))
            .query(&key),
    ))
    .await
}

async fn registry_download(State(g): State<Gateway>, Path(document): Path<i64>) -> Response {
    serve_file(authenticated(
        g.client.get(format!("{STORE}/registry/files/{document}")),
    ))
    .await
}

async fn serve_file(request: anyhow::Result<reqwest::RequestBuilder>) -> Response {
    let result = async {
        let response = request?.send().await?;
        let status = response.status();
        let mut builder = Response::builder().status(status);
        for name in [
            header::CONTENT_TYPE,
            header::CONTENT_DISPOSITION,
            header::CONTENT_LENGTH,
            header::X_CONTENT_TYPE_OPTIONS,
        ] {
            if let Some(value) = response.headers().get(&name) {
                builder = builder.header(name, value);
            }
        }
        let bytes = response.bytes().await?;
        Ok::<_, anyhow::Error>(builder.body(Body::from(bytes))?)
    }
    .await;
    result.unwrap_or_else(json_error)
}
