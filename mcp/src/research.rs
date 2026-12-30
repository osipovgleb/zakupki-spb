//! Research journal, placements and synchronization with Kanzo.
use crate::{Gateway, STORE};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

async fn save_from_feed(g: &Gateway, v: Value, enqueue: bool) -> Result<Value> {
    let id = v["id"].as_str().context("Нет номера закупки")?;
    let request = json!({"id":id});
    let item = if !enqueue || v["from_feed"] == true {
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
    command(&g.with_source("system"), "research_update", update).await
}

pub async fn command(g: &Gateway, op: &str, v: Value) -> Result<Value> {
    match op {
        "feed_save" | "research_enqueue" => save_from_feed(g, v, op == "research_enqueue").await,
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
            sync_after_write(g, &mut item).await;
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

pub(super) async fn sync_after_write(g: &Gateway, item: &mut Value) {
    if let Err(error) = sync_agent_work(g, item).await {
        // The journal revision is already committed. Never retry the write.
        item["kanzo_warning"] = json!(format!(
            "Этап сохранён. Проверьте статус задачи в Kanzo · {error}"
        ));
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
    let status = if item["waiting"] == true
        || item["phase"] == "ready"
        || item["phase"] == "not_recommended"
    {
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
