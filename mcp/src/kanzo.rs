//! Adapter for the HTTP API of the pinned, unmodified Kanzo distribution.
use super::{Gateway, STORE};
use anyhow::{Context, Result, bail, ensure};
use common::{KanzoBoard, TaskEdit};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::Mutex;

pub const KANZO: &str = "http://kanzo:4242";
const WORKER: &str = "http://agents:8082";
static PUBLISH: Mutex<()> = Mutex::const_new(());

async fn response(request: RequestBuilder) -> Result<Value> {
    let res = request.send().await.context("Нет связи с Kanzo")?;
    let status = res.status();
    let body = res.json::<Value>().await.context("Неверный ответ Kanzo")?;
    if !status.is_success() {
        bail!("Kanzo {status}: {}", body["error"])
    }
    Ok(body)
}
impl Gateway {
    pub async fn kanzo(&self, op: &str, a: Value) -> Result<Value> {
        match op {
            "kanzo_board" => {
                let b: KanzoBoard = serde_json::from_value(a)?;
                response(self.0.get(format!("{KANZO}/api/board")).query(&[
                    ("done", "all"),
                    ("q", b.query.as_deref().unwrap_or("")),
                    ("project", b.project.as_deref().unwrap_or("all")),
                ]))
                .await
            }
            "kanzo_publish" => self.publish(a).await,
            "kanzo_task" => {
                let id = a["task"].as_i64().filter(|i| *i > 0).context("task")?;
                let mut detail = response(self.0.get(format!("{KANZO}/api/tasks/{id}"))).await?;
                let ctx = self.post(STORE, "task_context", json!({"task":id})).await?;
                detail["card"] = ctx["card"].clone();
                Ok(detail)
            }
            "kanzo_update" => {
                let patch: TaskEdit = serde_json::from_value(a)?;
                ensure!(patch.task > 0, "Некорректная задача");
                let url = format!("{KANZO}/api/tasks/{}", patch.task);
                let mut fields = json!({});
                if let Some(s) = patch.status {
                    ensure!(
                        matches!(s.as_str(), "todo" | "doing" | "review" | "done"),
                        "Некорректный статус"
                    );
                    fields["status"] = json!(s);
                }
                if let Some(tags) = patch.tags {
                    ensure!(
                        tags.iter()
                            .all(|s| !s.contains(',') && !s.trim().is_empty()),
                        "Неверная метка"
                    );
                    fields["tags"] = json!(tags.join(","));
                }
                if !fields.as_object().unwrap().is_empty() {
                    response(self.0.request(Method::PATCH, &url).json(&fields)).await?;
                }
                if let Some(text) = patch.comment {
                    self.note(patch.task, &format!("MCP · {text}")).await?;
                }
                response(self.0.get(url)).await
            }
            _ => bail!("Нет метода"),
        }
    }
    async fn note(&self, task: i64, body: &str) -> Result<()> {
        response(
            self.0
                .post(format!("{KANZO}/api/tasks/{task}/comments"))
                .json(&json!({"body":body})),
        )
        .await?;
        Ok(())
    }

    // Only serialize publication, never keep a current project or session in memory.
    pub async fn publish(&self, key: Value) -> Result<Value> {
        let _guard = PUBLISH.lock().await;
        let current = self.post(STORE, "link", &key).await?;
        if let Some(id) = current["task"].as_i64() {
            let check = self.0.get(format!("{KANZO}/api/tasks/{id}")).send().await?;
            if check.status().is_success() {
                return Ok(current);
            }
            ensure!(check.status().as_u16() == 404, "Kanzo недоступен");
        }
        let history = self.post(STORE, "card_history", &key).await?;
        let c = &history["items"][0];
        let id = c["id"].as_str().context("id")?;
        let profile = c["profile"].as_str().context("profile")?;
        let result = response(self.0.get(format!("{KANZO}/api/projects"))).await?;
        if !result["projects"]
            .as_array()
            .context("Нет списка проектов")?
            .iter()
            .any(|v| v["slug"] == "zakupki")
        {
            response(
                self.0
                    .post(format!("{KANZO}/api/projects"))
                    .json(&json!({"slug":"zakupki","name":"Закупки Петербурга"})),
            )
            .await?;
        }
        let tag = format!("Закупка {profile}/{id}");
        let marker = format!("{tag}\n");
        let existing = response(self.0.get(format!("{KANZO}/api/board")).query(&[
            ("project", "zakupki"),
            ("done", "all"),
            ("q", tag.as_str()),
        ]))
        .await?;
        let task = if let Some(t) = existing["tasks"].as_array().and_then(|list| {
            list.iter().find(|t| {
                t["description"]
                    .as_str()
                    .is_some_and(|s| s.starts_with(&marker))
            })
        }) {
            t.clone()
        } else {
            response(self.0.post(format!("{KANZO}/api/tasks")).json(&json!({"project":"zakupki","title":c["title"],"description":format!("{marker}{}",c["url"].as_str().unwrap_or_default())}))).await?
        };
        let num = task["id"].as_i64().context("Kanzo не вернул ID")?;
        if task["url"].as_str().unwrap_or_default().is_empty() {
            response(
                self.0
                    .patch(format!("{KANZO}/api/tasks/{num}"))
                    .json(&json!({"url":c["url"]})),
            )
            .await?;
        }
        self.post(
            STORE,
            "link",
            json!({"profile":profile,"id":id,"task":num,"replaces":current["task"]}),
        )
        .await
    }

    pub async fn settings(&self) -> Result<Value> {
        let roles = self.post(STORE, "roles", json!({})).await?;
        let views = self.post(STORE, "views", json!({})).await?;
        let ready = response(self.0.get(format!("{WORKER}/ready")))
            .await
            .unwrap_or_default();
        Ok(
            json!({"roles":roles["items"],"views":views["items"],"configured":ready["configured"]==true}),
        )
    }

    pub async fn launch(&self, input: Value) -> Result<Value> {
        let id = input["task"]
            .as_i64()
            .filter(|i| *i > 0)
            .context("Откройте задачу")?;
        let instruction = input["instruction"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 12000)
            .context("Опишите поручение")?;
        let settings = self.settings().await?;
        ensure!(
            settings["configured"] == true,
            "Для запуска укажите MODEL_BASE_URL в .env и перезапустите agents"
        );
        let role = settings["roles"]
            .as_array()
            .and_then(|r| r.iter().find(|r| r["name"] == input["role"]))
            .context("Роль не найдена")?;
        ensure!(
            role["revision"] == input["revision"],
            "Роль изменилась. Обновите страницу"
        );
        let data = self.kanzo("kanzo_task", json!({"task":id})).await?;
        let job = json!({"role":role,"instruction":instruction,"data":data});
        let mut entry = match self
            .0
            .post(format!("{WORKER}/run"))
            .timeout(Duration::from_secs(250))
            .json(&job)
            .send()
            .await
        {
            Ok(res) if res.status().is_success() => res.json::<Value>().await?,
            _ => {
                json!({"error":"Сервис агентов не вернул результат. Проверьте историю карточки перед повтором."})
            }
        };
        entry["task"] = json!(id);
        entry["instruction"] = json!(instruction);
        entry["role"] = role["name"].clone();
        entry["model"] = role["model"].clone();
        entry["revision"] = role["revision"].clone();
        self.post(STORE, "run_record", &entry).await?;
        if let Some(text) = entry["output"].as_str() {
            let comment = format!(
                "{} · {}\n\n{text}",
                role["name"].as_str().unwrap_or_default(),
                role["model"].as_str().unwrap_or_default()
            );
            if self.note(id, &comment).await.is_err() {
                entry["warning"] =
                    json!("Ответ сохранён в журнале, но комментарий Kanzo не добавлен");
            }
        }
        Ok(entry)
    }
}
