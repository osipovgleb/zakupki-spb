//! Adapter for the HTTP API of the pinned, unmodified Kanzo distribution.
use super::{Gateway, STORE};
use anyhow::{Context, Result, bail, ensure};
use common::{KanzoBoard, TaskEdit};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use tokio::sync::Mutex;

pub use common::runtime::KANZO;
static PUBLISH: Mutex<()> = Mutex::const_new(());

fn purchase_work_stage(group: &Value) -> Option<&str> {
    if group["archived"] == 1 || group["managed"] == 1 {
        return None;
    }
    group["purchase"]["stage"]
        .as_str()
        .filter(|stage| common::on_purchases_board(stage))
}

pub fn hidden_purchase_tasks(groups: &Value) -> HashSet<i64> {
    let mut hidden: HashSet<i64> = groups["archived_tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .collect();
    for group in groups["items"].as_array().into_iter().flatten() {
        let canonical = group["links"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|link| link["project"] == "zakupki")
            .and_then(|link| link["task"].as_i64());
        hidden.extend(
            group["physical_links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|link| link["task"].as_i64())
                .filter(|id| Some(*id) != canonical),
        );
    }
    hidden
}

// Keep the discovery response small even when a board has thousands of tasks.
fn board_list(projects: &Value, group: Option<&Value>) -> Result<Value> {
    let mut research = json!({"kind":"research","name":"Исследования","tool":"research_enqueue"});
    if let Some(group) = group {
        research["linked"] = json!(group["in_research"] == 1);
    }
    let mut boards = vec![
        json!({"kind":"notes","name":"Мои задачи","tool":null}),
        research,
        json!({"kind":"primary","name":"Закупки","project":"zakupki","tool":null}),
    ];
    if let Some(group) = group {
        boards[2]["linked"] = json!(purchase_work_stage(group).is_some());
    }
    for p in projects["projects"]
        .as_array()
        .context("Нет списка досок")?
    {
        let slug = p["slug"].as_str().context("У доски нет идентификатора")?;
        let mut board =
            json!({"kind":"custom","name":p["name"],"project":slug,"tool":"project_link"});
        if slug == "zakupki" {
            continue;
        }
        if let Some(group) = group {
            let link = group["links"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|link| link["project"] == slug);
            board["linked"] = json!(link.is_some());
            board["excluded"] = json!(
                group["excluded_projects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|s| s == slug)
            );
            if let Some(link) = link {
                board["task"] = link["task"].clone();
            }
        }
        boards.push(board);
    }
    Ok(json!({"boards":boards}))
}

async fn response(request: RequestBuilder) -> Result<Value> {
    let res = request.send().await.context("Нет связи с Kanzo")?;
    let status = res.status();
    let body = res.json::<Value>().await.context("Неверный ответ Kanzo")?;
    if !status.is_success() {
        bail!("Kanzo {status}: {}", body["error"])
    }
    Ok(body)
}
fn custom_project(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| {
            (1..=80).contains(&s.len())
                && !matches!(*s, "." | ".." | "zakupki" | "all")
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        })
        .context("Укажите ключ тематической доски из kanzo_boards")
}

fn task_status(value: &str) -> Result<()> {
    ensure!(
        matches!(value, "todo" | "doing" | "review" | "done"),
        "Некорректный статус"
    );
    Ok(())
}

impl Gateway {
    async fn kanzo_project(&self, op: &str, a: &Value) -> Result<Value> {
        let slug = custom_project(&a["project"])?;
        let url = format!("{KANZO}/api/projects/{slug}");
        match op {
            "kanzo_project_create" => {
                response(
                    self.client
                        .post(format!("{KANZO}/api/projects"))
                        .json(&json!({"slug":slug,"name":a["name"]})),
                )
                .await
            }
            "kanzo_project_update" => {
                let mut fields = json!({});
                for key in ["name", "color"] {
                    if a[key].is_string() {
                        fields[key] = a[key].clone();
                    }
                }
                ensure!(fields != json!({}), "Укажите имя или цвет");
                response(self.client.patch(url).json(&fields)).await
            }
            "kanzo_project_move" => {
                response(
                    self.client
                        .post(format!("{url}/move"))
                        .json(&json!({"before":a["before"]})),
                )
                .await
            }
            "kanzo_project_delete" => {
                let result = response(self.client.delete(url)).await?;
                self.post(STORE, "purchase_board_clear", json!({"project":slug}))
                    .await?;
                Ok(result)
            }
            _ => bail!("Нет метода"),
        }
    }

    async fn editable_task(&self, task: i64, independent: bool) -> Result<()> {
        ensure!(task > 0, "Некорректная задача");
        let groups = self
            .post(STORE, "purchase_groups", json!({"task":task}))
            .await?;
        let items = groups["items"].as_array().context("Нет списка закупок")?;
        ensure!(
            !independent || items.is_empty(),
            "Для закупки используйте project_link или purchase_board_remove"
        );
        ensure!(
            items.iter().all(|g| g["archived"] != 1)
                && !groups["archived_tasks"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == task)),
            "Задача в архиве"
        );
        Ok(())
    }

    pub async fn kanzo(&self, op: &str, a: Value) -> Result<Value> {
        match op {
            "kanzo_project_create"
            | "kanzo_project_update"
            | "kanzo_project_move"
            | "kanzo_project_delete" => self.kanzo_project(op, &a).await,
            "kanzo_task_create" => {
                let project = custom_project(&a["project"])?;
                let projects = response(self.client.get(format!("{KANZO}/api/projects"))).await?;
                ensure!(
                    projects["projects"]
                        .as_array()
                        .is_some_and(|boards| boards.iter().any(|b| b["slug"] == project)),
                    "Доска не найдена"
                );
                response(self.client.post(format!("{KANZO}/api/tasks")).json(&a)).await
            }
            "kanzo_task_move" | "kanzo_task_delete" | "kanzo_comment_delete" => {
                let task = a["task"].as_i64().context("task")?;
                self.editable_task(task, op == "kanzo_task_delete").await?;
                let url = format!("{KANZO}/api/tasks/{task}");
                if op == "kanzo_task_delete" {
                    return response(self.client.delete(url)).await;
                }
                if op == "kanzo_comment_delete" {
                    let comment = a["comment"].as_i64().context("comment")?;
                    let detail = response(self.client.get(url)).await?;
                    ensure!(
                        detail["comments"]
                            .as_array()
                            .is_some_and(|comments| comments.iter().any(|c| c["id"] == comment)),
                        "Комментарий задачи не найден"
                    );
                    return response(
                        self.client
                            .delete(format!("{KANZO}/api/comments/{comment}")),
                    )
                    .await;
                }
                task_status(a["status"].as_str().context("status")?)?;
                response(self.client.post(format!("{url}/move")).json(&json!({
                    "status":a["status"],"before":a["before"]
                })))
                .await
            }
            "kanzo_boards" => {
                let input: common::research::BoardList = serde_json::from_value(a)?;
                let projects = response(self.client.get(format!("{KANZO}/api/projects"))).await?;
                if let Some(card) = input.card {
                    let groups = self.post(STORE, "purchase_groups", card).await?;
                    let group = groups["items"]
                        .get(0)
                        .context("Закупка не сохранена для этого поставщика")?;
                    board_list(&projects, Some(group))
                } else {
                    board_list(&projects, None)
                }
            }
            "kanzo_board" => {
                let b: KanzoBoard = serde_json::from_value(a)?;
                let mut url = reqwest::Url::parse(&format!("{KANZO}/api/board"))?;
                url.query_pairs_mut().extend_pairs([
                    ("done", "all"),
                    ("q", b.query.as_deref().unwrap_or("")),
                    ("project", b.project.as_deref().unwrap_or("all")),
                ]);
                self.purchase_board(url).await
            }
            "kanzo_publish" => self.publish(a).await,
            "kanzo_task" => {
                let id = a["task"].as_i64().filter(|i| *i > 0).context("task")?;
                let mut detail =
                    response(self.client.get(format!("{KANZO}/api/tasks/{id}"))).await?;
                let ctx = self.post(STORE, "task_context", json!({"task":id})).await?;
                detail["card"] = ctx["card"].clone();
                detail["documents"] = ctx["documents"].clone();
                detail["documents_next_offset"] = ctx["documents_next_offset"].clone();
                Ok(detail)
            }
            "kanzo_update" => {
                let patch: TaskEdit = serde_json::from_value(a.clone())?;
                self.editable_task(patch.task, patch.project.is_some())
                    .await?;
                if patch.project.is_some() {
                    custom_project(&a["project"])?;
                }
                if let Some(url) = patch.url.as_deref().filter(|s| !s.is_empty()) {
                    ensure!(
                        reqwest::Url::parse(url).is_ok_and(|v| matches!(
                            v.scheme(),
                            "http" | "https"
                        ) && v.has_host()
                            && v.username().is_empty()
                            && v.password().is_none()),
                        "Проверьте ссылку"
                    );
                }
                if let Some(s) = &patch.status {
                    task_status(s)?;
                }
                let url = format!("{KANZO}/api/tasks/{}", patch.task);
                let mut fields = json!({});
                for key in [
                    "title",
                    "description",
                    "status",
                    "project",
                    "priority",
                    "human",
                    "waits_on",
                    "url",
                ] {
                    if !a[key].is_null() {
                        fields[key] = a[key].clone();
                    }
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
                    response(self.client.request(Method::PATCH, &url).json(&fields)).await?;
                }
                if let Some(text) = patch.comment {
                    self.note(patch.task, &format!("MCP · {text}")).await?;
                }
                response(self.client.get(url)).await
            }
            _ => bail!("Нет метода"),
        }
    }
    async fn note(&self, task: i64, body: &str) -> Result<()> {
        response(
            self.client
                .post(format!("{KANZO}/api/tasks/{task}/comments"))
                .json(&json!({"body":body})),
        )
        .await?;
        Ok(())
    }

    // Only serialize publication, never keep a current project or session in memory.
    pub async fn publish(&self, key: Value) -> Result<Value> {
        let _guard = PUBLISH.lock().await;
        self.publish_primary(key).await
    }

    pub async fn publish_in(
        &self,
        key: Value,
        project: &str,
        move_from_research: bool,
    ) -> Result<Value> {
        if project == "zakupki" {
            ensure!(!move_from_research, "Выберите тематическую доску");
            return self.publish(key).await;
        }
        let projects = response(self.client.get(format!("{KANZO}/api/projects"))).await?;
        ensure!(
            projects["projects"]
                .as_array()
                .is_some_and(|items| items.iter().any(|board| board["slug"] == project)),
            "Доска не найдена"
        );
        self.publish(key.clone()).await?;
        self.post(
            STORE,
            "purchase_board_add",
            json!({"id":key["id"],"project":project,"move_from_research":move_from_research}),
        )
        .await
    }

    async fn publish_primary(&self, mut key: Value) -> Result<Value> {
        let project = "zakupki";
        let current = self
            .post(STORE, "link", json!({"id":key["id"],"project":project}))
            .await?;
        if let Some(id) = current["task"].as_i64() {
            let check = self
                .client
                .get(format!("{KANZO}/api/tasks/{id}"))
                .send()
                .await?;
            if check.status().is_success() {
                return Ok(current);
            }
            ensure!(check.status().as_u16() == 404, "Kanzo недоступен");
            let group = self.post(STORE, "purchase_groups", &key).await?;
            if let Some(link) = group["items"][0]["links"].as_array().and_then(|links| {
                links
                    .iter()
                    .find(|link| link["task"] == id && link["project"] == project)
            }) {
                key = json!({"id":link["id"]});
            }
        }
        let history = self.post(STORE, "card_history", &key).await?;
        let c = &history["items"][0];
        let id = c["id"].as_str().context("id")?;
        let result = response(self.client.get(format!("{KANZO}/api/projects"))).await?;
        if !result["projects"]
            .as_array()
            .context("Нет списка проектов")?
            .iter()
            .any(|v| v["slug"] == project)
        {
            response(
                self.client
                    .post(format!("{KANZO}/api/projects"))
                    .json(&json!({"slug":"zakupki","name":"Закупки"})),
            )
            .await?;
        }
        let tag = format!("Закупка {id}");
        let marker = format!("{tag}\n");
        let existing = response(self.client.get(format!("{KANZO}/api/board")).query(&[
            ("project", project),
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
            response(self.client.post(format!("{KANZO}/api/tasks")).json(&json!({"project":project,"title":c["title"],"description":format!("{marker}{}",c["url"].as_str().unwrap_or_default())}))).await?
        };
        let num = task["id"].as_i64().context("Kanzo не вернул ID")?;
        if task["url"].as_str().unwrap_or_default().is_empty() {
            response(
                self.client
                    .patch(format!("{KANZO}/api/tasks/{num}"))
                    .json(&json!({"url":c["url"]})),
            )
            .await?;
        }
        self.post(
            STORE,
            "link",
            json!({"id":id,"task":num,"project":project,"replaces":current["task"]}),
        )
        .await
    }

    pub async fn purchase_board(&self, url: reqwest::Url) -> Result<Value> {
        let project = url
            .query_pairs()
            .find(|(name, _)| name == "project")
            .map(|(_, value)| value.into_owned())
            .unwrap_or_else(|| "all".into());
        let mut upstream = url.clone();
        if project == "zakupki" {
            let filters: Vec<_> = url
                .query_pairs()
                .filter(|(key, _)| key != "project" && key != "done")
                .collect();
            upstream
                .query_pairs_mut()
                .clear()
                .extend_pairs([("project", "all"), ("done", "all")])
                .extend_pairs(filters);
        }
        let mut board = response(self.client.get(upstream)).await?;
        let groups = self.post(STORE, "purchase_groups", json!({})).await?;
        let archived = hidden_purchase_tasks(&groups);
        let groups = groups["items"].as_array().context("Нет списка закупок")?;
        let mut placements: HashMap<&str, HashSet<i64>> = HashMap::new();
        let mut purchase_work = HashMap::new();
        for group in groups {
            let links = group["links"].as_array().context("Нет привязок закупки")?;
            for link in links {
                if let (Some(name), Some(task)) = (link["project"].as_str(), link["task"].as_i64())
                {
                    if name != "zakupki" {
                        placements.entry(name).or_default().insert(task);
                    } else if let Some(stage) = purchase_work_stage(group) {
                        purchase_work.insert(task, (stage, &group["purchase"]));
                    }
                }
            }
        }
        if let Some(projects) = board["projects"].as_array_mut() {
            let open = purchase_work
                .values()
                .filter(|(stage, _)| !matches!(*stage, "completed" | "lost"))
                .count();
            let total = purchase_work.len();
            if let Some(existing) = projects.iter_mut().find(|item| item["slug"] == "zakupki") {
                existing["name"] = json!("Закупки");
                existing["open"] = json!(open);
                existing["total"] = json!(total);
            } else {
                projects.insert(
                    0,
                    json!({"slug":"zakupki","name":"Закупки","open":open,"total":total,"repos":[]}),
                );
            }
        }
        let mut primary_url = reqwest::Url::parse(&format!("{KANZO}/api/board"))?;
        primary_url
            .query_pairs_mut()
            .extend_pairs([("project", "zakupki"), ("done", "all")]);
        let primary = if placements.is_empty() {
            Value::Null
        } else {
            response(self.client.get(primary_url.clone())).await?
        };
        if let (Some(projects), Some(primary_tasks)) = (
            board["projects"].as_array_mut(),
            primary["tasks"].as_array(),
        ) {
            for entry in projects {
                let Some(ids) = entry["slug"].as_str().and_then(|slug| placements.get(slug)) else {
                    continue;
                };
                let mut total = 0;
                let mut open = 0;
                for task in primary_tasks {
                    if task["id"].as_i64().is_some_and(|id| ids.contains(&id)) {
                        total += 1;
                        open += u64::from(task["status"] != "done");
                    }
                }
                entry["total"] = json!(entry["total"].as_u64().unwrap_or(0) + total);
                entry["open"] = json!(entry["open"].as_u64().unwrap_or(0) + open);
            }
        }
        let tasks = board["tasks"].as_array_mut().context("Нет списка задач")?;
        tasks.retain(|task| !task["id"].as_i64().is_some_and(|id| archived.contains(&id)));
        if project == "zakupki" {
            tasks.retain_mut(|task| {
                let Some((stage, purchase)) =
                    task["id"].as_i64().and_then(|id| purchase_work.get(&id))
                else {
                    return false;
                };
                task["purchase_stage"] = json!(stage);
                task["purchase_details"] = json!({
                    "id":purchase["id"],"revision":purchase["revision"],"title":purchase["title"],"url":purchase["url"],
                    "price_kopecks":purchase["price_kopecks"],
                    "delivery_date":purchase["delivery_date"],"plan":purchase["plan"],
                });
                true
            });
        }
        if let Some(included) = placements.get(project.as_str()) {
            let filters: Vec<_> = url
                .query_pairs()
                .filter(|(name, _)| name != "project" && name != "done")
                .map(|(name, value)| (name.into_owned(), value.into_owned()))
                .collect();
            let filtered = if filters.is_empty() {
                primary
            } else {
                primary_url.query_pairs_mut().extend_pairs(filters);
                response(self.client.get(primary_url)).await?
            };
            tasks.extend(
                filtered["tasks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|task| task["id"].as_i64().is_some_and(|id| included.contains(&id)))
                    .cloned(),
            );
        }
        Ok(board)
    }

    pub async fn settings(&self) -> Result<Value> {
        let roles = self.post(STORE, "roles", json!({})).await?;
        let views = self.post(STORE, "views", json!({})).await?;
        Ok(json!({"roles":roles["items"], "views":views["items"]}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn board_catalog_includes_empty_boards_and_distinguishes_manual_exclusions() {
        let projects = json!({"projects":[{"slug":"zakupki","name":"Закупки Петербурга"},
          {"slug":"pens","name":"Ручки"},{"slug":"empty","name":"Ещё одна","total":0}]});
        let plain = board_list(&projects, None).unwrap();
        assert_eq!(plain["boards"].as_array().unwrap().len(), 5);
        assert!(plain["boards"][3].get("linked").is_none());
        let card = json!({"links":[{"project":"zakupki","task":5},{"project":"pens","task":5}],
          "in_research":1,"excluded_projects":["empty"]});
        let catalog = board_list(&projects, Some(&card)).unwrap();
        let boards = &catalog["boards"];
        assert!(boards[0]["tool"].is_null());
        assert_eq!(boards[1]["tool"], "research_enqueue");
        assert_eq!(boards[1]["linked"], true);
        assert_eq!(boards[2]["kind"], "primary");
        assert_eq!(boards[3]["task"], 5);
        assert_eq!(boards[3]["tool"], "project_link");
        assert_eq!(boards[4]["linked"], false);
        assert_eq!(boards[4]["excluded"], true);
    }
}
