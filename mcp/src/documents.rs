//! Contract vault: metadata through MCP, binary files through the store service.
use crate::{Gateway, STORE, authenticated, workspace};
use anyhow::Context;
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use common::{DocumentUpload, Documents, LOCAL_DOCUMENT_MAX_BYTES};
use std::time::Duration;

const TRANSFER_TIMEOUT: Duration = Duration::from_secs(60 * 60);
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
    headers: HeaderMap,
    body: Body,
) -> Response {
    let length = headers.get(header::CONTENT_LENGTH);
    if length
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|size| size > LOCAL_DOCUMENT_MAX_BYTES)
    {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({"error":"Размер документа не должен превышать 1 ГиБ"})),
        )
            .into_response();
    }
    let result = async {
        let mut upstream = authenticated(g.client.post(format!("{STORE}/files")))?
            .query(&meta)
            .timeout(TRANSFER_TIMEOUT)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(reqwest::Body::wrap_stream(body.into_data_stream()));
        if let Some(length) = length {
            upstream = upstream.header(header::CONTENT_LENGTH, length);
        }
        let response = upstream.send().await.context("Нет связи с хранилищем")?;
        let status = response.status();
        let value = response
            .json::<Value>()
            .await
            .unwrap_or_else(|_| json!({"error":"Не удалось сохранить документ"}));
        Ok((status, Json(value)).into_response())
    }
    .await;
    result.unwrap_or_else(json_error)
}

async fn download(
    State(g): State<Gateway>,
    Path(document): Path<i64>,
    Query(scope): Query<Documents>,
) -> Response {
    serve_file(
        authenticated(g.client.get(format!("{STORE}/files/{document}")))
            .map(|request| request.query(&scope).timeout(TRANSFER_TIMEOUT)),
    )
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
            header::CACHE_CONTROL,
        ] {
            if let Some(value) = response.headers().get(&name) {
                builder = builder.header(name, value);
            }
        }
        Ok::<_, anyhow::Error>(builder.body(Body::from_stream(response.bytes_stream()))?)
    }
    .await;
    result.unwrap_or_else(json_error)
}
