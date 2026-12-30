//! Scheduled public snapshots, plus orchestration of purchase / Kanzo / research operations.
//! Only the HTTP service runs this worker. No timers per WebView or MCP session.
use crate::{Gateway, STORE, board};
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

fn destinations(item: &Value, rules: &Value) -> HashSet<String> {
    let text = ["title", "customer", "risks"]
        .map(|k| item[k].as_str().unwrap_or(""))
        .join(" ")
        .to_lowercase()
        .replace('ё', "е");
    rules
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|rule| {
            let term = rule["term"]
                .as_str()?
                .trim()
                .to_lowercase()
                .replace('ё', "е");
            if term.is_empty() || !text.contains(&term) {
                return None;
            }
            Some(rule["project"].as_str()?.to_owned())
        })
        .collect()
}

pub async fn route(g: &Gateway, mut item: Value) -> Result<Value> {
    let settings = g.post(STORE, "feed_status", json!({})).await?;
    let key = json!({"profile":item["profile"],"id":item["id"]});
    let mut errors = vec![];
    for project in destinations(&item, &settings["rules"]) {
        if item["links"]
            .as_array()
            .is_some_and(|list| list.iter().any(|l| l["project"] == project))
        {
            continue;
        }
        match g.publish_in(key.clone(), &project).await {
            Ok(link) => {
                if let Some(links) = item["links"].as_array_mut() {
                    links.push(json!({"project":project,"task":link["task"]}))
                }
            }
            Err(e) => errors.push(format!("{project} · {e}")),
        }
    }
    if !errors.is_empty() {
        item["routing_warnings"] = json!(errors);
    }
    Ok(item)
}

async fn save_from_feed(g: &Gateway, v: Value, enqueue: bool) -> Result<Value> {
    let profile = v["profile"].as_str().context("Выберите поставщика")?;
    let id = v["id"].as_str().context("Нет номера закупки")?;
    let key = json!({"id":id,"profile":profile});
    let mut item = key.clone();
    let existing = match g.post(STORE, "card_history", &key).await {
        Ok(data) => Some(data),
        Err(e) if e.to_string().starts_with("404:") => None,
        Err(e) => return Err(e),
    };
    if v["from_feed"] == true || existing.is_none() {
        let snapshot = g.post(STORE, "feed_read", json!({})).await?;
        let row = snapshot["data"]["rows"]
            .as_array()
            .and_then(|list| list.iter().find(|i| i["id"] == id))
            .context("Закупка покинула ленту. Обновите список.")?;
        for field in ["number", "deadline", "max_sum", "customer"] {
            item[field] = row[field].clone();
        }
        if let Some(data) = existing {
            ensure!(
                data["items"][0]["url"]
                    .as_str()
                    .is_some_and(|url| url.contains(&format!("/procedure/form/view/{id}/"))),
                "У поставщика есть другая карточка с таким номером. Откройте её для проверки."
            );
        } else {
            board::ensure_profile(g, profile).await?;
            g.post(STORE,"card_save",json!({"profile":profile,"id":id,"revision":0,"stage":"inbox",
              "title":row["title"],"url":row["detail_url"],"decision":"","decision_url":null,"result":null})).await?;
        }
    }
    let primary = g.publish(key.clone()).await;
    let mut saved = if enqueue {
        let record = g.post(STORE, "research_enqueue", item).await?;
        route(g, record).await?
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
        "feed_configure" | "research_get" | "research_board" => g.post(STORE, op, v).await,
        "feed_save" | "research_enqueue" => save_from_feed(g, v, op == "research_enqueue").await,
        // Manual moves between journal phases are independent of Kanzo task status.
        "research_update" => route(g, g.post(STORE, op, v).await?).await,
        _ => research_command(g, op, v).await,
    }
}

pub async fn research_command(g: &Gateway, op: &str, v: Value) -> Result<Value> {
    match op {
        "research_get" => g.post(STORE, op, v).await,
        "research_update" => {
            let mut item = route(g, g.post(STORE, op, v).await?).await?;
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
                json!({"profile":input.profile,"id":input.id}),
                &input.project,
            )
            .await
        }
        _ => bail!("Неизвестное действие"),
    }
}

// An agent may research a batch without a chat attached to each purchase.
// Only its journal writes advance the primary task. Leave other projects alone.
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
    let status = if item["phase"] == "ready" {
        "done"
    } else {
        "doing"
    };
    if card["human"] == true || card["status"] == status || card["project"] != "zakupki" {
        return Ok(());
    }
    // A newer reply, manual stage move or completed calculation takes precedence.
    let latest = g
        .post(
            STORE,
            "research_get",
            json!({"id":item["id"],"profile":item["profile"]}),
        )
        .await?;
    if item["revision"] == latest["revision"] {
        g.kanzo("kanzo_update", json!({"task":task,"status":status}))
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routing_uses_public_title_buyer_and_identified_risks_once() {
        let rules = json!([{"term":"Ручк","project":"pens"},{"term":"РУЧКИ","project":"pens"},{"term":"штраф","project":"risks"},{"term":"нева","project":"region"},{"term":"секрет","project":"no"}]);
        let result = destinations(
            &json!({"title":"Ручки","customer":"Нева","risks":"Штрафы","note":"секрет"}),
            &rules,
        );
        assert_eq!(
            result,
            HashSet::from(["pens".into(), "risks".into(), "region".into()])
        );
    }
}
