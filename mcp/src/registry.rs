//! Keep public purchases available offline. Only the registry service talks to
//! the site, including file downloads. All requests share its rate limiter.
use crate::{Gateway, LOCAL, REGISTRY, STORE, authenticated};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn command(g: &Gateway, op: &str, args: Value) -> Result<Value> {
    match op {
        "feed_read" | "feed_status" | "feed_refresh" | "feed_configure" => {
            crate::feed::command(g, op, args).await
        }
        "detail_cached" => cached(g, args).await,
        "detail_refresh" => refresh(g, args).await,
        "registry_progress" | "registry_columns" | "history" => g.post(STORE, op, args).await,
        _ => query(g, op, args).await,
    }
}

// Only these five public requests may cross the registry boundary.
pub(super) async fn query(g: &Gateway, op: &str, args: Value) -> Result<Value> {
    let kind = match op {
        "search" | "pick" => "summary",
        "offers" | "detail" => op,
        "categories" => return g.post(REGISTRY, op, args).await,
        _ => bail!("Неизвестная команда реестра"),
    };
    let mut answer = g.post(REGISTRY, op, args).await?;
    let rows = if kind == "summary" {
        answer["rows"].clone()
    } else {
        json!([&answer])
    };
    let data = json!({"kind":kind,"observed_at":answer["fetched_utc"],"rows":rows});
    if let Err(e) = g.post(STORE, "observe", data).await {
        answer["history_warning"] = json!(format!("Снимок не сохранён: {e}"));
    }
    Ok(answer)
}

async fn cached(g: &Gateway, args: Value) -> Result<Value> {
    let mut result = g.post(STORE, "detail_cached", args).await?;
    if let Some(files) = result
        .get_mut("detail")
        .and_then(|d| d["files"].as_array_mut())
    {
        for file in files {
            if let Some(key) = file["local_id"].as_i64() {
                file["local_url"] = json!(format!("{LOCAL}/registry/files/{key}"));
            }
        }
    }
    Ok(result)
}

async fn check(g: &Gateway, op: &str, args: &Value) -> Result<()> {
    let data = query(g, op, args.clone()).await?;
    if let Some(error) = data["history_warning"].as_str() {
        bail!("{error}")
    }
    Ok(())
}

async fn refresh(g: &Gateway, args: Value) -> Result<Value> {
    let args = json!(serde_json::from_value::<common::Id>(args)?);
    let before = cached(g, args.clone()).await?;
    ensure!(
        before["excluded"] != true,
        "Сначала верните тендер из архива"
    );
    check(g, "detail", &args).await?;
    let warning = check(g, "offers", &args).await.err();
    let mut after = cached(g, args).await?;
    after["changes"] = json!(changes(&before, &after));
    if let Some(e) = warning {
        after["warning"] = json!(format!("Не удалось проверить оферты. {e}"));
    }
    Ok(after)
}

fn changes(before: &Value, after: &Value) -> Vec<&'static str> {
    let mut changes = Vec::new();
    let old = &before["detail"];
    let new = &after["detail"];
    if old.is_null() {
        changes.push("загружена карточка");
    } else if old["revision"] != new["revision"] {
        for (label, keys) in [
            ("статус", &["status"][..]),
            ("цена", &["max_sum"]),
            ("срок подачи", &["deadline"]),
            ("описание", &["title", "description"]),
            (
                "поставка и исполнение",
                &["delivery_place", "delivery_period", "contract_deadline"],
            ),
            ("состав закупки", &["items"]),
            ("сведения и условия", &["sections"]),
        ] {
            if keys.iter().any(|k| old[*k] != new[*k]) {
                changes.push(label);
            }
        }
        // A local download can finish while the registry is being checked.
        let documents = |d: &Value| {
            d["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| json!([f["url"], f["name"], f["title"], f["version"]]))
                .collect::<Vec<_>>()
        };
        if documents(old) != documents(new) {
            changes.push("документы");
        }
    }
    let bids = &before["offers"];
    let latest = &after["offers"];
    if bids.is_null() {
        if latest["offers_on_page"].as_u64().is_some_and(|n| n > 0) {
            changes.push("загружены оферты");
        }
    } else if bids["revision"] != latest["revision"] {
        changes.push("оферты");
    }
    changes
}

async fn download(g: &Gateway, task: &Value) -> Result<()> {
    let remote = task["remote_id"].as_str().context("Нет номера файла")?;
    let job = task["job"].as_i64().context("Нет номера загрузки")?;
    let res = authenticated(g.client.get(format!("{REGISTRY}/files/{remote}")))?
        .send()
        .await?;
    if !res.status().is_success() {
        bail!("{}", res.text().await?)
    }
    let bytes = res.bytes().await?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= common::DOCUMENT_MAX_BYTES,
        "Неверный размер файла"
    );
    authenticated(g.client.post(format!("{STORE}/registry/files/{job}")))?
        .body(bytes)
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub async fn watch(g: Gateway) {
    // Prioritize text during the initial backfill, but keep downloading
    // attachments and offers as new lots keep arriving.
    let mut kinds = ["detail", "detail", "file", "detail", "detail", "offers"]
        .into_iter()
        .cycle();
    loop {
        let next = g
            .post(STORE, "registry_next", json!({"prefer":kinds.next()}))
            .await;
        let Ok(task) = next else {
            tokio::time::sleep(Duration::from_secs(10)).await;
            continue;
        };
        let result = match task["kind"].as_str() {
            Some(op @ ("detail" | "offers")) => check(&g, op, &json!({"id":task["id"]})).await,
            Some("file") => download(&g, &task).await,
            _ => {
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if let Err(error) = result {
            let _ = g
                .post(
                    STORE,
                    "registry_failure",
                    json!({"job":task["job"],"message":error.to_string()}),
                )
                .await;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_local_downloads_and_first_empty_check_from_real_changes() {
        let before = json!({"detail":{"revision":7,"status":"Подача оферт","files":[{"id":"34"}]}});
        let mut after = before.clone();
        after["detail"]["files"][0]["local_id"] = json!(9);
        after["offers"] = json!({"revision":8,"offers_on_page":0});
        assert!(changes(&before, &after).is_empty());
        let mut updated = after.clone();
        updated["detail"]["revision"] = json!(9);
        updated["detail"]["deadline"] = json!("2027-01-11T12:00");
        updated["offers"] = json!({"revision":10,"offers_on_page":1});
        assert_eq!(changes(&after, &updated), vec!["срок подачи", "оферты"]);
    }
}
