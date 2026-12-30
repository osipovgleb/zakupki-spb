//! Same-origin gateway to Kanzo. Never forward cookies or credentials from either side.
use crate::{Gateway, STORE, kanzo::KANZO};
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Path, Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use serde_json::{Value, json};

pub fn router(g: Gateway) -> Router {
    Router::new()
        .route(
            "/workspace/mascotkit.js",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
                        (header::CONTENT_ENCODING, "gzip"),
                    ],
                    include_bytes!("mascotkit.js.gz").as_slice(),
                )
            }),
        )
        .route(
            "/workspace/ui.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!(concat!(env!("OUT_DIR"), "/ui.js")),
                )
            }),
        )
        .route(
            "/workspace/ui.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!(concat!(env!("OUT_DIR"), "/ui.css")),
                )
            }),
        )
        .route(
            "/workspace/i18n/ru.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("i18n/ru.js"),
                )
            }),
        )
        .route("/workspace/{op}", post(command))
        .route("/", get(proxy))
        .route("/api/{*path}", any(proxy))
        .route("/images/{*path}", get(proxy))
        .route("/i18n/zh-cn.js", get(proxy))
        .route("/app.js", get(proxy))
        .route("/sw.js", get(proxy))
        .route("/icon.png", get(proxy))
        .route("/logo.png", get(proxy))
        .route("/manifest.webmanifest", get(proxy))
        .route("/changelog.md", get(proxy))
        .layer(middleware::from_fn(local))
        .with_state(g)
}

pub(super) async fn local(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if !matches!(host.split(':').next(), Some("127.0.0.1" | "localhost"))
        || (!matches!(*req.method(), Method::GET | Method::HEAD)
            && req.headers().get("origin").and_then(|h| h.to_str().ok())
                != Some(format!("http://{host}").as_str()))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut res = next.run(req).await;
    res.headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    res.headers_mut()
        .insert(header::REFERRER_POLICY, "same-origin".parse().unwrap());
    res
}
async fn command(
    State(g): State<Gateway>,
    Path(op): Path<String>,
    Json(v): Json<Value>,
) -> Response {
    let r = match op.as_str() {
        "feed_read" | "feed_status" | "feed_refresh" | "feed_configure" | "feed_save"
        | "feed_exclude" | "research_enqueue" | "research_get" | "research_board"
        | "research_update" | "project_link" => crate::radar::command(&g, &op, v).await,
        "board_field_layouts"
        | "board_field_layout_save"
        | "board_field_values"
        | "board_field_values_save" => g.post(STORE, &op, v).await,
        "research_started" if common::runtime::DESKTOP => crate::radar::started(&g, v).await,
        "settings" => g.settings().await,
        "archive_list" => g.post(STORE, &op, v).await,
        "archive_note" | "archive_task" | "tender_decide" | "order_status"
            if !common::runtime::DESKTOP =>
        {
            g.post(STORE, &op, v).await
        }
        "tender_item" | "personal_task" | "bid_package" | "pick" | "detail_cached" => {
            g.dispatch(&op, v).await
        }
        "detail_refresh" => crate::registry::refresh(&g, v).await,
        "registry_progress" | "registry_columns" => g.post(STORE, &op, v).await,
        "notes_board" | "note_save" | "note_move" | "note_delete" if !common::runtime::DESKTOP => {
            g.post(STORE, &op, v).await
        }
        "knowledge_get" | "knowledge_save" | "notes_search" | "research_reply" | "agents"
        | "agent_get" | "agent_main" | "agent_save" | "research_link" => {
            g.post(STORE, &op, v).await
        }
        "workspace_search" | "card_history" | "documents" | "purchase_groups" | "document_link" => {
            g.post(STORE, &op, v).await
        }
        "purchase_board_remove" => g.post(STORE, &op, v).await,
        "purchase_save" => crate::board::save(&g, v).await,
        "kanzo_publish" => g.publish(v).await,
        "task_context" | "role_save" | "view_save" => g.post(STORE, &op, v).await,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match r {
        Ok(mut v) => {
            public_result(&op, &mut v);
            Json(v).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":e.to_string()})),
        )
            .into_response(),
    }
}

pub(super) fn public_result(op: &str, value: &mut Value) {
    if matches!(
        op,
        "board"
            | "card_history"
            | "card_save"
            | "purchase_save"
            | "research_board"
            | "research_get"
            | "research_enqueue"
            | "tender_item"
            | "personal_task"
            | "research_decline"
            | "bid_package"
            | "order_status"
            | "tender_decide"
            | "research_started"
            | "research_update"
            | "research_reply"
            | "purchase_groups"
            | "task_context"
            | "kanzo_task"
            | "documents"
            | "document_link"
            | "workspace_search"
            | "notes_search"
            | "notes_board"
            | "note_save"
            | "feedback_list"
    ) {
        fn remove_scope(value: &mut Value) {
            match value {
                Value::Object(fields) => {
                    fields.remove("profile");
                    fields.values_mut().for_each(remove_scope);
                }
                Value::Array(items) => items.iter_mut().for_each(remove_scope),
                _ => {}
            }
        }
        remove_scope(value);
    }
}
async fn proxy(State(g): State<Gateway>, req: Request) -> Response {
    let path = req.uri().path().to_owned();
    if path.starts_with("/api/") {
        let section = path.split('/').nth(2).unwrap_or("");
        if !matches!(
            section,
            "board"
                | "changes"
                | "events"
                | "projects"
                | "tasks"
                | "comments"
                | "search"
                | "images"
                | "settings"
                | "ping"
        ) && !(req.method() == Method::GET && matches!(section, "network" | "update" | "sync"))
        {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let pq = req
        .uri()
        .path_and_query()
        .map(|s| s.as_str())
        .unwrap_or("/");
    let method = req.method().clone();
    if method == Method::GET && path == "/api/board" {
        let result = match reqwest::Url::parse(&format!("{KANZO}{pq}")) {
            Ok(url) => g.purchase_board(url).await,
            Err(error) => Err(error.into()),
        };
        return match result {
            Ok(data) => Json(data).into_response(),
            Err(error) => workspace_error(error.to_string()),
        };
    }
    let mut upstream = g
        .client
        .request(req.method().clone(), format!("{KANZO}{pq}"));
    if let Some(t) = req.headers().get(header::CONTENT_TYPE) {
        upstream = upstream.header(header::CONTENT_TYPE, t)
    }
    let Ok(body) = to_bytes(req.into_body(), 8 * 1024 * 1024).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let fields = serde_json::from_slice::<Value>(&body).unwrap_or_default();
    let affected =
        if method == Method::DELETE || (method == Method::PATCH && !fields["project"].is_null()) {
            path.strip_prefix("/api/tasks/")
                .and_then(|id| id.parse::<i64>().ok())
                .into_iter()
                .collect()
        } else if method == Method::POST && path == "/api/tasks/bulk" && fields["delete"] == true {
            fields["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
    if !affected.is_empty() {
        let groups = match g.post(STORE, "purchase_groups", json!({})).await {
            Ok(groups) => groups,
            Err(error) => return workspace_error(error.to_string()),
        };
        if groups["items"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|group| {
                group["physical_links"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|link| {
                        link["task"]
                            .as_i64()
                            .is_some_and(|id| affected.contains(&id))
                    })
            })
        {
            return workspace_error(
                "Для закупки используйте «Добавить на доску» или «Убрать с доски»",
            );
        }
    }
    if matches!(method, Method::DELETE | Method::PATCH) && path == "/api/projects/zakupki" {
        return workspace_error("«Закупки» — встроенная доска");
    }
    let Ok(res) = upstream.body(body).send().await else {
        return (
            StatusCode::BAD_GATEWAY,
            "Kanzo ещё не готов. Обновите страницу.",
        )
            .into_response();
    };
    let mut builder = Response::builder().status(res.status());
    let success = res.status().is_success();
    if success
        && method == Method::DELETE
        && let Some(project) = path
            .strip_prefix("/api/projects/")
            .filter(|p| !p.contains('/'))
        && let Err(error) = g
            .post(STORE, "purchase_board_clear", json!({"project":project}))
            .await
    {
        return workspace_error(error.to_string());
    }
    for key in [
        "content-type",
        "content-security-policy",
        "x-content-type-options",
        "x-kanzo-version",
    ] {
        if let Some(v) = res.headers().get(key) {
            builder = builder.header(key, v);
        }
    }
    let Ok(data) = res.bytes().await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let out = if method == Method::GET && path == "/api/search" && success {
        let groups = match g.post(STORE, "purchase_groups", json!({})).await {
            Ok(groups) => groups,
            Err(error) => return workspace_error(error.to_string()),
        };
        let mut tasks: Vec<Value> = match serde_json::from_slice(&data) {
            Ok(tasks) => tasks,
            Err(error) => return workspace_error(error.to_string()),
        };
        let hidden = crate::kanzo::hidden_purchase_tasks(&groups);
        tasks.retain(|task| !task["id"].as_i64().is_some_and(|id| hidden.contains(&id)));
        Body::from(serde_json::to_vec(&tasks).unwrap())
    } else if path == "/" {
        Body::from(
            String::from_utf8_lossy(&data)
                .replace(
                    "</head>",
                    &format!(r#"{}<link rel="stylesheet" href="/workspace/ui.css"><script src="/workspace/i18n/ru.js"></script></head>"#,
                        if common::runtime::DESKTOP {r#"<meta name="zakaz-desktop">"#} else {""}),
                )
                .replace(
                    "</body>",
                    r#"<script src="/workspace/documents.js"></script><script src="/workspace/ui.js"></script></body>"#,
                ),
        )
    } else if path == "/app.js" && success {
        Body::from(format!(
            "{}\n{}",
            String::from_utf8_lossy(&data),
            include_str!("i18n/kanzo.js")
        ))
    } else {
        Body::from(data)
    };
    builder.body(out).unwrap()
}

fn workspace_error(message: impl Into<String>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":message.into()})),
    )
        .into_response()
}
