//! Scheduled public snapshots, plus orchestration of purchase / Kanzo / research operations.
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
        let result = g
            .dispatch("search", json!({"page":page,"limit":50,"status":"3"}))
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

async fn save_from_feed(g: &Gateway, v: Value, enqueue: bool) -> Result<Value> {
    let id = v["id"].as_str().context("Нет номера закупки")?;
    let request = json!({"id":id});
    let item = if v["from_feed"] == true {
        g.post(STORE, "feed_take", request).await?
    } else {
        match g.post(STORE, "card_history", &request).await {
            Ok(_) => request,
            Err(e) if e.to_string().starts_with("404:") => {
                g.post(STORE, "feed_take", request).await?
            }
            Err(e) => return Err(e),
        }
    };
    let key = json!({"id":item["id"]});
    let primary = g.publish(key.clone()).await;
    let mut saved = if enqueue {
        g.post(STORE, "research_enqueue", item).await?
    } else {
        key
    };
    match primary {
        Ok(link) => saved["task"] = link["task"].clone(),
        Err(e) => {
            saved["kanzo_warning"] = json!(format!("Карточка сохранена. Повторите привязку · {e}"))
        }
    }
    Ok(saved)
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
        "feed_configure" | "feed_exclude" | "research_board" => g.post(STORE, op, v).await,
        "feed_save" | "research_enqueue" => save_from_feed(g, v, op == "research_enqueue").await,
        // Manual moves between journal phases are independent of Kanzo task status.
        "research_update" => g.post(STORE, op, v).await,
        _ => research_command(g, op, v).await,
    }
}

// Only a new task-bound chat may take a freshly queued tender into work.
// If the agent already wrote a finding, leave that newer revision alone.
pub async fn started(g: &Gateway, input: Value) -> Result<Value> {
    let chat = g
        .post(
            STORE,
            "chat",
            json!({"action":"get", "thread":input["thread"]}),
        )
        .await?;
    let item = g
        .post(STORE, "research_get", json!({"id":input["id"]}))
        .await?;
    let task = chat["task"].as_i64().context("Чат не связан с задачей")?;
    ensure!(
        item["links"].as_array().is_some_and(|links| links
            .iter()
            .any(|l| l["project"] == "zakupki" && l["task"] == task)),
        "Чат относится к другой закупке"
    );
    if item["phase"] != "queued" || item["revision"] != 1 {
        return Ok(item);
    }
    if chat["phase"] == "error" {
        let mut queued = item;
        queued["kanzo_warning"] = json!("Тендер в очереди. Проверьте ошибку в чате задачи.");
        return Ok(queued);
    }
    let update = json!({"id":item["id"],"revision":item["revision"],"phase":"specs",
        "note":format!("Проверка поручена агенту «{}».",chat["agent"].as_str().unwrap_or_default()),
        "next_action":item["next_action"]});
    research_command(g, "research_update", update).await
}

pub async fn research_command(g: &Gateway, op: &str, v: Value) -> Result<Value> {
    match op {
        "research_get" => {
            let mut item = g.post(STORE, op, v).await?;
            if let Some(boards) = item["placements"].as_array_mut() {
                let mut statuses = std::collections::HashMap::new();
                for board in boards.iter_mut().filter(|b| b["archived"] != 1) {
                    let Some(task) = board["task"].as_i64() else {
                        continue;
                    };
                    if !statuses.contains_key(&task)
                        && let Ok(detail) = g.kanzo("kanzo_task", json!({"task":task})).await
                    {
                        statuses.insert(task, detail["task"]["status"].clone());
                    }
                    if let Some(status) = statuses.get(&task) {
                        board["status"] = status.clone();
                    }
                }
            }
            Ok(item)
        }
        "research_update" => {
            if v["phase"] == "ready" {
                let record = g.post(STORE, "research_get", json!({"id":v["id"]})).await?;
                ensure!(
                    record["related_purchases"]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|c| c["plan"].is_object())),
                    "Запишите товары и услуги через tender_item и перечитайте research_get перед передачей на одобрение."
                );
            }
            let mut item = g.post(STORE, op, v).await?;
            if let Err(error) = sync_agent_work(g, &item).await {
                // The journal revision is already committed. Never retry the write.
                item["kanzo_warning"] = json!(format!(
                    "Этап сохранён. Проверьте статус задачи в Kanzo · {error}"
                ));
            }
            Ok(item)
        }
        "project_link" => {
            let input: common::research::ProjectLink = serde_json::from_value(v)?;
            g.publish_in(
                json!({"id":input.id}),
                &input.project,
                input.move_from_research,
            )
            .await
        }
        _ => bail!("Неизвестное действие"),
    }
}

// An agent may research a batch without a chat attached to each purchase.
// Its journal writes advance the same task on every board.
async fn sync_agent_work(g: &Gateway, item: &Value) -> Result<()> {
    let Some(task) = item["links"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|link| link["project"] == "zakupki")
        .and_then(|link| link["task"].as_i64())
    else {
        return Ok(());
    };
    let detail = g.kanzo("kanzo_task", json!({"task":task})).await?;
    let card = &detail["task"];
    let status = if item["waiting"] == true || item["phase"] == "ready" {
        "review"
    } else {
        "doing"
    };
    if card["status"] == status || card["project"] != "zakupki" {
        return Ok(());
    }
    // A newer reply, manual stage move or completed calculation takes precedence.
    let latest = g
        .post(STORE, "research_get", json!({"id":item["id"]}))
        .await?;
    if item["revision"] == latest["revision"] {
        g.kanzo("kanzo_update", json!({"task":task,"status":status}))
            .await?;
    }
    Ok(())
}
