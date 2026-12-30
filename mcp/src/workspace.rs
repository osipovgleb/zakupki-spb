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
                    concat!(
                        include_str!("work.js"),
                        "\n",
                        include_str!("portraits.js"),
                        "\n",
                        include_str!("team.js"),
                        "\n",
                        include_str!("registry.js"),
                        "\n",
                        include_str!("radar.js"),
                        "\n",
                        include_str!("catalog.js"),
                        "\n",
                        include_str!("agents.js"),
                        "\n",
                        include_str!("discovery.js"),
                        "\n",
                        include_str!("ui.js")
                    ),
                )
            }),
        )
        .route(
            "/workspace/ui.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    concat!(
                        include_str!("radar.css"),
                        "\n",
                        include_str!("registry.css"),
                        "\n",
                        include_str!("ui.css"),
                        "\n",
                        include_str!("catalog.css"),
                        "\n",
                        include_str!("agents.css"),
                        "\n",
                        include_str!("team.css"),
                        "\n",
                        include_str!("mascots.css")
                    ),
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
        | "research_enqueue" | "research_get" | "research_board" | "research_update"
        | "project_link" => crate::radar::command(&g, &op, v).await,
        "settings" => g.settings().await,
        "pick" | "detail_cached" => g.dispatch(&op, v).await,
        "detail_refresh" => crate::registry::refresh(&g, v).await,
        "registry_progress" => g.post(STORE, "registry_progress", json!({})).await,
        "notes_board" | "note_save" | "note_delete" | "visit_summary" | "visit_read"
            if !common::runtime::DESKTOP =>
        {
            g.post(STORE, &op, v).await
        }
        "knowledge_get" | "knowledge_save" | "notes_search" | "research_reply" | "work_board"
        | "work_move" | "agents" | "agent_get" | "agent_save" => g.post(STORE, &op, v).await,
        "workspace_search" | "profile_get" | "profiles" | "card_history" | "documents" => {
            g.post(STORE, &op, v).await
        }
        "purchase_save" => crate::board::save(&g, v).await,
        "supplier_save" => crate::board::supplier(&g, v).await,
        "kanzo_publish" => g.publish(v).await,
        "task_context" | "role_save" | "view_save" => g.post(STORE, &op, v).await,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":e.to_string()})),
        )
            .into_response(),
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
    let mut upstream = g
        .client
        .request(req.method().clone(), format!("{KANZO}{pq}"));
    if let Some(t) = req.headers().get(header::CONTENT_TYPE) {
        upstream = upstream.header(header::CONTENT_TYPE, t)
    }
    let Ok(body) = to_bytes(req.into_body(), 8 * 1024 * 1024).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let Ok(res) = upstream.body(body).send().await else {
        return (
            StatusCode::BAD_GATEWAY,
            "Kanzo ещё не готов. Обновите страницу.",
        )
            .into_response();
    };
    let mut builder = Response::builder().status(res.status());
    let success = res.status().is_success();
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
    let out = if path == "/" {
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
