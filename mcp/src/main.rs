//! Stateless MCP over Streamable HTTP. Only the registry knows the shopping site.
mod board;
mod client;
mod documents;
mod kanzo;
mod radar;
mod registry;
mod tools;
mod workspace;
use anyhow::{Result, bail};
use axum::routing::get;
use common::*;
use reqwest::Client;
use rmcp::{
    model::CallToolResult,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{env, time::Duration};

use common::runtime::{LOCAL, REGISTRY, STORE};

#[derive(Clone)]
struct Gateway {
    client: Client,
    via_mcp: bool,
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
    async fn post(&self, base: &str, op: &str, args: impl Serialize) -> Result<Value> {
        let res = authenticated(self.client.post(format!("{base}/v1/{op}")))?
            .json(&args)
            .send()
            .await?;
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

    async fn dispatch(&self, op: &str, args: Value) -> Result<Value> {
        let (operation, params) = match op {
            "research_decline" => {
                let decline: workflow::Decline = serde_json::from_value(args)?;
                return self.post(STORE,"tender_decide",json!({"id":decline.id,"revision":decline.revision,"action":"unviable","reason":decline.reason})).await;
            }
            "tender_item" => {
                let mut item = self.post(STORE, op, args).await?;
                match self.publish(json!({"id":item["id"]})).await {
                    Ok(link) => item["task"] = link["task"].clone(),
                    Err(e) => item["kanzo_warning"] = json!(e.to_string()),
                }
                return Ok(item);
            }
            "research_enqueue" => return Box::pin(radar::command(self, op, args)).await,
            "detail_cached" => return registry::cached(self, args).await,
            "research_get" | "research_update" | "project_link" => {
                return radar::research_command(self, op, args).await;
            }
            "kanzo_boards" | "kanzo_board" | "kanzo_task" | "kanzo_update" | "kanzo_publish" => {
                return self.kanzo(op, args).await;
            }
            "card_save" => {
                let mut card = self.post(STORE, op, args).await?;
                if card["revision"] == 1 {
                    let key = json!({"id":card["id"]});
                    if let Err(error) = self.publish(key).await {
                        card["kanzo_warning"] = json!(format!(
                            "Данные сохранены. Повторите kanzo_publish: {error}"
                        ));
                    }
                }
                return Ok(card);
            }
            "search" | "pick" | "offers" | "detail" | "categories" => (op, args),
            _ => return self.post(STORE, op, args).await,
        };
        let mut answer = self.post(REGISTRY, operation, params).await?;
        let (kind, rows) = match operation {
            "search" | "pick" => ("summary", answer["rows"].clone()),
            "offers" | "detail" => (operation, json!([&answer])),
            _ => return Ok(answer),
        };
        let data = json!({"kind":kind,"observed_at":answer["fetched_utc"],"rows":rows});
        if let Err(e) = self.post(STORE, "observe", data).await {
            answer["history_warning"] = json!(format!("Снимок не сохранён: {e}"));
        }
        Ok(answer)
    }
    async fn forward(&self, operation: &str, args: impl Serialize) -> CallToolResult {
        if self.via_mcp {
            let reply = client::rpc(
                &self.client,
                "tools/call",
                json!({"name":operation,"arguments":args}),
            )
            .await;
            return match reply.and_then(|result| Ok(serde_json::from_value(result)?)) {
                Ok(result) => result,
                Err(error) => CallToolResult::structured_error(json!({"error":error.to_string()})),
            };
        }
        match self.dispatch(operation, json!(args)).await {
            Ok(mut v) => {
                workspace::public_result(operation, &mut v);
                CallToolResult::structured(v)
            }
            Err(e) => CallToolResult::structured_error(json!({"error":e.to_string()})),
        }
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
    if let Some(cmd) = env::args().nth(1) {
        #[cfg(feature = "desktop")]
        if cmd == "stdio" {
            use rmcp::ServiceExt;
            Gateway {
                client,
                via_mcp: true,
            }
            .serve(rmcp::transport::stdio_pipes())
            .await?
            .waiting()
            .await?;
            return Ok(());
        }
        return client::cli(client, &cmd).await;
    }
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(65536)
        .with_allowed_hosts(["localhost", "127.0.0.1", "::1", "mcp"])
        .enforce_origin_validation();
    let gateway = Gateway {
        client,
        via_mcp: false,
    };
    let web = board::router()
        .merge(documents::router(gateway.clone()))
        .merge(workspace::router(gateway.clone()));
    let worker = gateway.clone();
    let mcp = StreamableHttpService::new(
        move || Ok(gateway.clone()),
        NeverSessionManager::default().into(),
        config,
    );
    let api = runtime::internal(axum::Router::new().route_service("/mcp", mcp))?;
    let app = web.merge(api).route("/health", get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind(runtime::WEB_BIND).await?;
    tokio::spawn(registry::watch(worker.clone()));
    tokio::spawn(radar::watch(worker));
    axum::serve(listener, app).await?;
    Ok(())
}
