//! Local MCP client shared by the CLI and the desktop stdio adapter.
use crate::{authenticated, tools::Part};
use anyhow::{Result, bail, ensure};
use common::runtime::LOCAL;
use reqwest::Client;
use serde_json::{Value, json};
use std::{env, io::Read, time::Duration};

const VERSION: &str = "2026-07-28";

// Both CLI and Codex use the app's gateway. One process serializes Kanzo publication.
// Read the new credential on each call so surviving Codex sessions can reconnect.
pub(super) async fn rpc(client: &Client, part: Part, method: &str, mut p: Value) -> Result<Value> {
    p["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion":VERSION,
        "io.modelcontextprotocol/clientCapabilities":{},
        "io.modelcontextprotocol/clientInfo":{"name":"zakupki-cli","version":env!("CARGO_PKG_VERSION")}
    });
    // Set by the app for a single stdio turn. The model supplies no identity.
    if part == Part::Kanban
        && common::runtime::DESKTOP
        && method == "tools/call"
        && let Ok(writer) = env::var("ZAKAZ_SPB_WRITER")
    {
        p["_meta"]["ru.zakaz-spb/writer"] = json!(writer);
    }
    let mut req = client
        .post(format!("{LOCAL}{}", part.path()))
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", VERSION);
    if let Some(name) = p["name"].as_str() {
        req = req.header("Mcp-Name", name);
    }
    let req = authenticated(req)?;
    let res = req
        .header("Mcp-Method", method)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":p}))
        .send()
        .await
        .map_err(|e| {
            if e.is_connect() {
                anyhow::anyhow!("Нет связи с приложением. Откройте Zakaz SPB на Mac")
            } else {
                e.into()
            }
        })?;
    ensure!(
        !res.headers().contains_key("Mcp-Session-Id"),
        "Unexpected session"
    );
    let status = res.status();
    let body = res.text().await?;
    ensure!(status.is_success(), "{status} {body}");
    let rpc: Value = serde_json::from_str(&body)?;
    if let Some(err) = rpc.get("error") {
        bail!("{err}")
    }
    Ok(rpc["result"].clone())
}

pub(super) async fn health(client: &Client) -> Result<()> {
    client
        .get(format!("{LOCAL}/health"))
        .timeout(Duration::from_secs(2))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub(super) async fn cli(
    client: &Client,
    part: Part,
    cmd: &str,
    mut args: impl Iterator<Item = String>,
) -> Result<()> {
    let mut p = json!({});
    let method = match cmd {
        "discover" => "server/discover",
        "list" => "tools/list",
        "call" => {
            let name = args
                .next()
                .ok_or_else(|| anyhow::anyhow!("call TOOL [JSON|-]"))?;
            let input = match args.next().as_deref() {
                Some("-") => {
                    let mut s = String::new();
                    std::io::stdin().take(65537).read_to_string(&mut s)?;
                    s
                }
                Some(s) => s.into(),
                None => "{}".into(),
            };
            ensure!(input.len() <= 65536, "Слишком большой запрос");
            p["name"] = json!(name);
            p["arguments"] = serde_json::from_str(input.trim_start_matches('\u{feff}'))?;
            "tools/call"
        }
        _ => bail!("list | discover | call TOOL [JSON|-]"),
    };
    let result = rpc(client, part, method, p).await?;
    let value = result.get("structuredContent").unwrap_or(&result);
    if result["isError"] == true {
        bail!("{value}")
    }
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
