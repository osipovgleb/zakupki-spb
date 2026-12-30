//! Stateless MCP over Streamable HTTP. Only the registry knows the shopping site.
mod board;
mod client;
mod documents;
mod feed;
mod kanban;
mod kanzo;
mod registry;
mod research;
mod tools;
mod workspace;
use anyhow::{Result, bail};
use axum::routing::get;
use common::runtime;
use reqwest::Client;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
};
use serde::Serialize;
use serde_json::Value;
use std::{env, time::Duration};
use tools::{Part, Server};

use common::runtime::{LOCAL, REGISTRY, STORE};

#[derive(Clone)]
struct Gateway {
    client: Client,
    source: String,
}

fn authenticated(request: reqwest::RequestBuilder) -> Result<reqwest::RequestBuilder> {
    Ok(if runtime::DESKTOP {
        request.bearer_auth(
            runtime::token().map_err(|_| anyhow::anyhow!("Откройте Zakaz SPB на Mac"))?,
        )
    } else {
        request
    })
}

impl Gateway {
    fn with_source(&self, source: &str) -> Self {
        Self {
            source: source.into(),
            ..self.clone()
        }
    }

    fn writer(&self, meta: &rmcp::model::RequestMetaObject) -> Self {
        match meta.get("ru.zakaz-spb/writer").and_then(Value::as_str) {
            Some(id)
                if runtime::DESKTOP
                    && id.len() == 32
                    && id.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                self.with_source(&format!("mcp/{id}"))
            }
            _ => self.with_source("mcp"),
        }
    }

    async fn post(&self, base: &str, op: &str, args: impl Serialize) -> Result<Value> {
        let mut req = authenticated(self.client.post(format!("{base}/v1/{op}")))?;
        if base == STORE {
            req = req.header("x-zakaz-source", &self.source);
        }
        let res = req.json(&args).send().await?;
        let code = res.status();
        let body = res.bytes().await?;
        if !code.is_success() {
            let reason = serde_json::from_slice::<Value>(&body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_owned))
                .unwrap_or_else(|| String::from_utf8_lossy(&body).chars().take(300).collect());
            bail!("{}: {}", code.as_u16(), reason);
        }
        Ok(serde_json::from_slice(&body)?)
    }
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(100))
        .build()?;
    let gateway = Gateway {
        client,
        source: "mcp".into(),
    };
    let mut args = env::args().skip(1);
    if let Some(arg) = args.next() {
        if arg == "health" {
            return client::health(&gateway.client).await;
        }
        let part = Part::parse(&arg)?;
        let cmd = args
            .next()
            .ok_or_else(|| anyhow::anyhow!("list | discover | call TOOL [JSON|-] | stdio"))?;
        #[cfg(feature = "desktop")]
        if cmd == "stdio" {
            use rmcp::ServiceExt;
            Server {
                gateway,
                part,
                via_mcp: true,
            }
            .serve(rmcp::transport::stdio_pipes())
            .await?
            .waiting()
            .await?;
            return Ok(());
        }
        return client::cli(&gateway.client, part, &cmd, args).await;
    }
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(65536)
        .with_allowed_hosts(["localhost", "127.0.0.1", "::1", "mcp"])
        .enforce_origin_validation();
    let web = board::router()
        .merge(documents::router(gateway.with_source("ui")))
        .merge(workspace::router(gateway.with_source("ui")));
    let worker = gateway.with_source("system");
    let mut api = axum::Router::new();
    for part in Part::ALL {
        let server = Server {
            gateway: gateway.clone(),
            part,
            via_mcp: false,
        };
        let mcp = StreamableHttpService::new(
            move || Ok(server.clone()),
            NeverSessionManager::default().into(),
            config.clone(),
        );
        api = api.route_service(part.path(), mcp);
    }
    let api = runtime::internal(api)?;
    let app = web.merge(api).route("/health", get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind(runtime::WEB_BIND).await?;
    tokio::spawn(registry::watch(worker.clone()));
    tokio::spawn(feed::watch(worker));
    axum::serve(listener, app).await?;
    Ok(())
}
