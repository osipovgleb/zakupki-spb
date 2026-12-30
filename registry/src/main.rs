mod parse;
mod search;

use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{SecondsFormat, Utc};
use common::{DOCUMENT_MAX_BYTES, Id, Pick, Search, Term, runtime};
use parse::{Query, SITE, digits};
use reqwest::Client;
use serde_json::{Value, json};
use std::{env, sync::Arc, time::Duration};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep_until, timeout};

#[derive(Clone)]
struct Site {
    client: Client,
    // Shared only to space out calls to the public site. No search or session data.
    next_request: Arc<Mutex<Instant>>,
}

fn validate_text(s: &str) -> Result<()> {
    ensure!(
        !s.trim().is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control),
        "Пустой или слишком длинный запрос"
    );
    Ok(())
}

impl Site {
    async fn request(&self, path: &str, params: &Query, seconds: u64) -> Result<reqwest::Response> {
        let req = self
            .client
            .get(format!("{SITE}/{path}"))
            .query(params)
            .timeout(Duration::from_secs(seconds))
            .build()?;
        {
            let mut next = self.next_request.lock().await;
            sleep_until(*next).await;
            *next = Instant::now() + Duration::from_secs(1);
        }
        let res = self
            .client
            .execute(req)
            .await
            .context("Соединение с реестром не установлено")?;
        ensure!(
            res.status() == StatusCode::OK,
            "Реестр вернул HTTP {}",
            res.status()
        );
        Ok(res)
    }
    async fn get(&self, path: &str, params: &Query) -> Result<(String, String)> {
        // A reset on page two must not discard an entire feed refresh. Retry
        // this GET once through the same limiter, never join partial bodies.
        match self.get_once(path, params).await {
            Err(e) if e.is::<reqwest::Error>() => self.get_once(path, params).await,
            result => result,
        }
    }
    async fn get_once(&self, path: &str, params: &Query) -> Result<(String, String)> {
        let res = self.request(path, params, 25).await?;
        let source = res.url().to_string();
        let bytes = read_body(res, 16 * 1024 * 1024).await?;
        Ok((
            source,
            String::from_utf8(bytes)?
                .trim_start_matches('\u{feff}')
                .to_string(),
        ))
    }
    async fn file(&self, id: &str) -> Result<Vec<u8>> {
        ensure!(digits(id) && id.len() <= 18, "Неверный номер документа");
        let path = format!("procedures/file/download/procedure-document/{id}");
        // Large scans can take longer than an HTML page. The MCP timeout is 100s.
        let res = self.request(&path, &Query::new(), 90).await?;
        ensure!(
            res.headers()
                .get("content-disposition")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s.starts_with("attachment"))
                && !res
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|s| s.starts_with("text/html")),
            "Реестр не вернул вложение"
        );
        let bytes = read_body(res, DOCUMENT_MAX_BYTES).await?;
        ensure!(!bytes.is_empty(), "Пустой документ");
        Ok(bytes)
    }
    async fn single(&self, id: String, offers: bool) -> Result<Value> {
        if !digits(&id) || id.len() > 18 || id.starts_with('0') {
            return Err(InvalidInput("Нужен внутренний ID закупки".into()).into());
        }
        let path = if offers {
            format!("procedure/{id}/search?withNds=1&view=true")
        } else {
            format!("procedure/form/view/{id}/")
        };
        let (source, body) = self.get(&path, &Query::new()).await?;
        let mut result = if offers {
            parse::offers(&body)?
        } else {
            parse::detail(&body)?
        };
        result["id"] = json!(id);
        Ok(sourced(result, source))
    }
    async fn categories(&self, t: Term) -> Result<Value> {
        validate_text(&t.term).map_err(InvalidInput::from)?;
        let params = Query::from([("search".into(), t.term)]);
        let (source, body) = self
            .get("mte/classifier/selector/category-search", &params)
            .await?;
        Ok(sourced(parse::categories(&body)?, source))
    }
}

async fn read_body(mut res: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    while let Some(b) = res.chunk().await.context("Ответ реестра обрывается")?
    {
        ensure!(
            bytes.len() + b.len() <= limit,
            "Ответ реестра больше {} МиБ",
            limit / 1024 / 1024
        );
        bytes.extend_from_slice(&b);
    }
    Ok(bytes)
}

async fn file(State(site): State<Site>, Path(id): Path<String>) -> Response {
    match site.file(&id).await {
        Ok(bytes) => bytes.into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

fn sourced(mut v: Value, url: String) -> Value {
    v["source"] = json!(url.trim_end_matches('?'));
    v["fetched_utc"] = json!(Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));
    v
}

async fn reply(work: impl Future<Output = Result<Value>>) -> Response {
    match timeout(Duration::from_secs(85), work).await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => {
            let code = if e.is::<InvalidInput>() {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::BAD_GATEWAY
            };
            (code, Json(json!({"error":e.to_string()}))).into_response()
        }
        Err(_) => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(json!({"error":"Реестр не ответил вовремя. Уточните условия поиска."})),
        )
            .into_response(),
    }
}
#[derive(Debug)]
struct InvalidInput(String);
impl std::fmt::Display for InvalidInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for InvalidInput {}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(25))
        .build()?;
    if env::args().nth(1).as_deref() == Some("health") {
        client
            .get(if runtime::DESKTOP {
                "http://127.0.0.1:18780/health"
            } else {
                "http://127.0.0.1:8080/health"
            })
            .send()
            .await?
            .error_for_status()?;
        return Ok(());
    }
    let site = Site {
        client,
        next_request: Arc::new(Mutex::new(Instant::now())),
    };
    let app=Router::new()
        .route("/files/{id}",get(file))
        .route("/v1/validate",post(|Json(p):Json<Pick>|async move{reply(search::validate(p)).await}))
        .route("/v1/search",post(|State(s):State<Site>,Json(p):Json<Search>|async move{reply(s.search(p)).await}))
        .route("/v1/pick",post(|State(s):State<Site>,Json(p):Json<Pick>|async move{reply(s.pick(p)).await}))
        .route("/v1/detail",post(|State(s):State<Site>,Json(p):Json<Id>|async move{reply(s.single(p.id,false)).await}))
        .route("/v1/offers",post(|State(s):State<Site>,Json(p):Json<Id>|async move{reply(s.single(p.id,true)).await}))
        .route("/v1/categories",post(|State(s):State<Site>,Json(p):Json<Term>|async move{reply(s.categories(p)).await}))
        .layer(DefaultBodyLimit::max(65536)).with_state(site);
    let app = runtime::internal(app)?.route("/health", get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind(runtime::REGISTRY_BIND).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
impl From<anyhow::Error> for InvalidInput {
    fn from(e: anyhow::Error) -> Self {
        Self(e.to_string())
    }
}
