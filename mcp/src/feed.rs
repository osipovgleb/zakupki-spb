//! Background refresh of the public tender feed.
//! Only the HTTP service runs this worker. No timers per WebView or MCP session.
use crate::{Gateway, STORE};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::sync::Mutex;

static REFRESH: Mutex<()> = Mutex::const_new(());

pub async fn watch(g: Gateway) {
    loop {
        if let Ok(status) = g.post(STORE, "feed_status", json!({})).await
            && status["due"] == 1
            && status["attempted"] != 0
        {
            refresh(g.clone());
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
}
fn refresh(g: Gateway) {
    let Ok(guard) = REFRESH.try_lock() else {
        return;
    };
    tokio::spawn(async move {
        let _guard = guard;
        if let Err(e) = fetch_all(&g).await {
            let _ = g
                .post(
                    STORE,
                    "feed_failure",
                    json!({"message":format!("Не удалось обновить ленту. {e}")}),
                )
                .await;
        }
    });
}

async fn fetch_all(g: &Gateway) -> Result<()> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let mut page = 1;
    loop {
        let result =
            crate::registry::query(g, "search", json!({"page":page,"limit":50,"status":"3"}))
                .await?;
        let total = result["total_on_site"]
            .as_u64()
            .context("Нет счётчика реестра")?;
        let batch = result["rows"].as_array().context("Нет строк реестра")?;
        ensure!(
            result["page"] == page && (!batch.is_empty() || total == 0),
            "Неполный ответ реестра"
        );
        for item in batch {
            let id = item["id"].as_str().context("Нет номера закупки")?;
            if item["status"] == "Подача оферт" && seen.insert(id.to_owned()) {
                rows.push(item.clone());
            }
        }
        if page == 1 && !result["next_page"].is_null() {
            g.post(
                STORE,
                "feed_preview",
                json!({"rows":rows,"total":total,"pages":1}),
            )
            .await?;
        }
        if result["next_page"].is_null() {
            // The registry can change during pagination. Keep the coverage counter alongside the snapshot.
            ensure!(
                rows.len() as u64 >= total,
                "Во время загрузки состав реестра изменился. Повторите обновление."
            );
            g.post(
                STORE,
                "feed_replace",
                json!({"rows":rows,"total":total,"pages":page}),
            )
            .await?;
            return Ok(());
        }
        ensure!(
            result["next_page"] == page + 1 && page < 200,
            "Не удалось прочитать все страницы"
        );
        page += 1;
    }
}

pub async fn command(g: &Gateway, op: &str, v: Value) -> Result<Value> {
    match op {
        "feed_refresh" => {
            refresh(g.clone());
            Ok(json!({"refreshing":true}))
        }
        "feed_read" | "feed_status" => {
            let mut status = g.post(STORE, op, json!({})).await?;
            if op == "feed_read" && status["attempted"] == 0 && status["minutes"] != 0 {
                refresh(g.clone());
            }
            status["refreshing"] = json!(REFRESH.try_lock().is_err());
            Ok(status)
        }
        "feed_configure" => g.post(STORE, op, v).await,
        _ => bail!("Неизвестная команда ленты"),
    }
}
