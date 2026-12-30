//! The store process is the only owner of the data volume.
mod agents;
mod board_fields;
mod chats;
mod cleanup;
mod documents;
mod lookup;
mod purchases;
mod radar;
mod registry;
mod schedules;
mod sqlite;
mod team;
mod tenders;
mod workflow;
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    routing::{get, post},
};
use common::*;
use serde_json::{Value, json};
use std::{
    env,
    sync::{Arc, Mutex},
};
use url::Url;

#[derive(Debug)]
enum Fault {
    Input(String),
    Conflict,
    Missing,
    MissingDocument,
}
impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input(m) => f.write_str(m),
            Self::Conflict => f.write_str(
                "Версия изменилась. Прочитайте актуальные данные и согласуйте изменения.",
            ),
            Self::Missing => f.write_str("Закупка или запись не найдена"),
            Self::MissingDocument => f.write_str("Документ не найден у этой закупки"),
        }
    }
}
impl std::error::Error for Fault {}
fn bad(m: impl ToString) -> Fault {
    Fault::Input(m.to_string())
}

struct Snapshot {
    id: String,
    kind: String,
    observed_at: String,
    data: Value,
}

/// Implement this boundary with a different adapter for a server deployment.
/// Mutations with a revision must check it atomically, including concurrent creates.
trait Repository: Send {
    fn set_author(&mut self, source: &str) -> Result<()>;
    fn registry(&self, op: &str, data: Value) -> Result<Value>;
    fn registry_file(&mut self, job: i64, bytes: Vec<u8>) -> Result<()>;
    fn read_registry_file(&self, job: i64) -> Result<(String, Vec<u8>)>;
    fn inventory(&self) -> Result<Value>;
    fn team(&self, op: &str, data: Value) -> Result<Value>;
    fn schedules(&mut self, operation: schedules::Operation) -> Result<Value>;
    fn work(&mut self, op: &str, data: Value) -> Result<Value>;
    fn chats(&mut self, operation: chats::Operation) -> Result<Value>;
    fn feed(&mut self, op: &str, data: Value) -> Result<Value>;
    fn research(&mut self, op: &str, data: Value) -> Result<Value>;
    fn search(&self, request: WorkspaceSearch) -> Result<Value>;
    fn settings(&self, kind: &str) -> Result<Value>;
    fn setting(&self, kind: &str, name: &str) -> Result<Option<Value>>;
    fn save_setting(&mut self, kind: &str, body: Value) -> Result<Value>;
    fn link(
        &mut self,
        key: CardKey,
        project: &str,
        task: Option<i64>,
        previous: Option<i64>,
    ) -> Result<Value>;
    fn context(&self, task: i64) -> Result<Value>;
    fn save_run(&mut self, task: i64, body: Value) -> Result<Value>;
    fn prices(&self, p: ProfilePage) -> Result<Value>;
    fn set_prices(&mut self, p: PriceBatch) -> Result<Value>;
    fn feedback(&self, p: ProfilePage) -> Result<Value>;
    fn add_feedback(&mut self, f: Feedback) -> Result<Value>;
    fn record(&mut self, events: Vec<Snapshot>) -> Result<()>;
    fn history(&self, q: History) -> Result<Value>;
    fn board(&self, b: Board) -> Result<Value>;
    fn card_history(&self, k: CardKey) -> Result<Value>;
    fn save_card(&mut self, c: Card) -> Result<Value>;
    fn documents(&self, q: Documents) -> Result<Value>;
    fn save_document(
        &mut self,
        meta: DocumentUpload,
        file: documents::DocumentData,
    ) -> Result<Value>;
    fn document(
        &self,
        key: Option<CardKey>,
        document: i64,
    ) -> Result<(String, documents::DocumentData)>;
    fn link_document(&mut self, change: common::DocumentLink) -> Result<Value>;
}

fn valid_key(s: &str) -> bool {
    (1..=80).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}
fn valid_url(s: &str) -> bool {
    s.len() <= 2048
        && !s.chars().any(char::is_control)
        && Url::parse(s).is_ok_and(|u| {
            matches!(u.scheme(), "https" | "http")
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
fn required(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max
}

fn snapshots(mut body: Value) -> Result<Vec<Snapshot>> {
    let kind = body["kind"].as_str().context("Нет типа снимка")?.to_owned();
    ensure!(
        matches!(kind.as_str(), "summary" | "detail" | "offers"),
        bad("Неизвестный тип")
    );
    let observed_at = body["observed_at"]
        .as_str()
        .context("Нет времени")?
        .to_owned();
    let rows = body["rows"].as_array_mut().context("Нет строк")?;
    ensure!(rows.len() <= 100, bad("Слишком много записей"));
    rows.drain(..)
        .map(|mut row| {
            let id = row["id"].as_str().context("Нет ID")?.to_owned();
            ensure!(valid_key(&id), bad("Неверный ID"));
            let obj = row.as_object_mut().context("Ожидается объект")?;
            for key in ["source", "fetched_utc", "matched_by"] {
                obj.remove(key);
            }
            Ok(Snapshot {
                id,
                kind: kind.clone(),
                observed_at: observed_at.clone(),
                data: row,
            })
        })
        .collect()
}

#[cfg(test)]
fn handle(repo: &mut dyn Repository, op: &str, body: Value) -> Result<Value> {
    handle_from(repo, op, body, "")
}

fn handle_from(
    repo: &mut dyn Repository,
    op: &str,
    mut body: Value,
    source: &str,
) -> Result<Value> {
    // Embedded agents report findings. The owner's buttons and explicit chat
    // decisions use the UI channel, never the agent's per-turn MCP writer.
    if op == "tender_decide" && source.starts_with("mcp/") {
        ensure!(
            !matches!(
                body["action"].as_str(),
                Some("unviable" | "rejected" | "archived" | "expired" | "cancelled")
            ),
            bad(
                "Решение принимает владелец. Сохраните рекомендацию через research_update без закрытия тендера."
            )
        );
    }
    repo.set_author(source)?;
    let scoped = matches!(
        op,
        "card_save"
            | "feed_take"
            | "card_history"
            | "board"
            | "link"
            | "price_list"
            | "price_upsert"
            | "feedback_list"
            | "feedback_add"
            | "research_get"
            | "research_update"
            | "research_enqueue"
            | "research_reply"
            | "research_link"
            | "tender_decide"
            | "tender_start_error"
            | "tender_item"
            | "order_status"
            | "personal_task"
            | "similar_chats"
            | "knowledge_append"
            | "bid_package"
            | "purchase_board_add"
    ) || matches!(
        op,
        "notes_search" | "notes_board" | "documents" | "document_link" | "purchase_groups"
    ) && body["id"].is_string();
    if let Some(fields) = body.as_object_mut() {
        if !cfg!(test) {
            fields.remove("profile");
        }
        if scoped && !fields.get("profile").is_some_and(Value::is_string) {
            fields.insert("profile".to_owned(), json!(common::WORKSPACE_SCOPE));
        }
    }
    macro_rules! decode {
        ($t:ty) => {
            serde_json::from_value::<$t>(body).map_err(bad)?
        };
    }
    match op {
        "detail_cached" | "registry_next" | "registry_failure" | "registry_progress"
        | "registry_columns" => {
            return repo.registry(op, body);
        }
        "schedule" if runtime::DESKTOP || cfg!(test) => {
            return repo.schedules(decode!(schedules::Operation));
        }
        "cleanup_preview" if runtime::DESKTOP => return repo.inventory(),
        "board_field_layouts"
        | "board_field_layout_save"
        | "board_field_values"
        | "board_field_values_save" => return repo.team(op, body),
        "knowledge_get"
        | "knowledge_save"
        | "notes_search"
        | "archive_list"
        | "archive_task"
        | "archive_note"
        | "notes_board"
        | "note_save"
        | "note_move"
        | "note_delete"
        | "purchase_groups"
        | "purchase_board_add"
        | "purchase_board_remove"
        | "purchase_board_clear" => return repo.team(op, body),
        "work_board" | "work_move" => return repo.work(op, body),
        "chat" if runtime::DESKTOP || cfg!(test) => {
            let op = decode!(chats::Operation);
            op.validate()?;
            return repo.chats(op);
        }
        "feed_preview" | "feed_status" | "feed_read" | "feed_replace" | "feed_failure"
        | "feed_take" | "feed_configure" | "feed_exclude" => {
            return repo.feed(op, body);
        }
        "research_get" | "research_board" | "research_update" | "research_enqueue"
        | "research_reply" | "research_link" | "tender_decide" | "tender_item" | "order_status"
        | "personal_task" | "similar_chats" | "knowledge_append" | "bid_package"
        | "tender_followups" | "tender_start_error" => {
            return repo.research(op, body);
        }
        "workspace_search" => {
            let q = decode!(WorkspaceSearch);
            ensure!(
                q.query.chars().count() <= 200 && q.profile.as_deref().is_none_or(valid_key),
                bad("Проверьте поисковый запрос")
            );
            return repo.search(q);
        }
        "roles" => return repo.settings("role"),
        "agents" | "agent_main" => return repo.team(op, body),
        "agent_get" => {
            let key = decode!(AgentKey);
            let value = repo
                .setting("agent", &key.name)?
                .ok_or_else(|| bad("Агент не найден"))?;
            ensure!(
                key.revision.is_none_or(|v| value["revision"] == v),
                Fault::Conflict
            );
            return Ok(json!(serde_json::from_value::<Agent>(value)?));
        }
        "agent_save" => {
            let a = decode!(Agent);
            ensure!(
                required(&a.name, 80)
                    && required(&a.prompt, 8000)
                    && a.model.len() <= 180
                    && a.options.valid(),
                bad("Проверьте имя и инструкции агента")
            );
            return repo.save_setting("agent", json!(a));
        }
        "views" => return repo.settings("view"),
        "role_save" => {
            let r = decode!(Role);
            ensure!(
                required(&r.name, 80) && required(&r.prompt, 8000),
                bad("Проверьте имя и базовый промпт роли")
            );
            return repo.save_setting("role", json!(r));
        }
        "view_save" => {
            let v = decode!(SavedView);
            ensure!(
                required(&v.name, 80) && required(&v.query, 512),
                bad("Нужны название и фильтр Kanzo")
            );
            return repo.save_setting("view", json!(v));
        }
        "task_context" => return repo.context(decode!(TaskId).task),
        "run_record" => {
            let task = body["task"].as_i64().filter(|id| *id > 0).context("task")?;
            return repo.save_run(task, body);
        }
        "link" => {
            let task = body["task"].as_i64();
            let k = CardKey {
                profile: body["profile"].as_str().unwrap_or_default().into(),
                id: body["id"].as_str().unwrap_or_default().into(),
            };
            ensure!(
                valid_key(&k.profile) && valid_key(&k.id) && task.is_none_or(|id| id > 0),
                bad("Неверная ссылка на задачу")
            );
            let project = body["project"].as_str().unwrap_or("zakupki");
            ensure!(valid_key(project), bad("Неверный проект"));
            return repo.link(k, project, task, body["replaces"].as_i64());
        }
        _ => {}
    }
    if matches!(
        op,
        "card_save" | "card_history" | "history" | "feedback_add"
    ) {
        ensure!(
            body["id"].as_str().is_some_and(valid_key),
            bad("Неверный id")
        );
    }
    match op {
        "price_list" => repo.prices(decode!(ProfilePage)),
        "price_upsert" => {
            let batch = decode!(PriceBatch);
            ensure!(
                (1..=100).contains(&batch.items.len()),
                bad("Нужно 1–100 позиций")
            );
            let mut seen = std::collections::HashSet::new();
            for i in &batch.items {
                ensure!(
                    required(&i.sku, 120)
                        && seen.insert(&i.sku)
                        && required(&i.name, 300)
                        && required(&i.unit, 40)
                        && i.unit_kopecks > 0
                        && chrono::NaiveDate::parse_from_str(&i.as_of, "%Y-%m-%d").is_ok(),
                    bad("Проверьте SKU, название, единицу, стоимость в копейках, дату и дубли")
                );
            }
            repo.set_prices(batch)
        }
        "feedback_list" => repo.feedback(decode!(ProfilePage)),
        "feedback_add" => repo.add_feedback(decode!(Feedback)),
        "observe" => {
            repo.record(snapshots(body)?)?;
            Ok(json!({"ok":true}))
        }
        "history" => {
            let h = decode!(History);
            ensure!(
                matches!(
                    h.kind.as_deref(),
                    None | Some("summary" | "detail" | "offers")
                ) && (1..=50).contains(&h.limit.unwrap_or(10)),
                bad("Проверьте kind и limit")
            );
            repo.history(h)
        }
        "board" => repo.board(decode!(Board)),
        "documents" => {
            let q = decode!(Documents);
            ensure!(
                q.profile.as_deref().is_none_or(valid_key)
                    && (q.id.is_none() || q.profile.is_some())
                    && q.id.as_deref().is_none_or(valid_key),
                bad("Неверный идентификатор закупки")
            );
            repo.documents(q)
        }
        "document_link" => {
            let change = decode!(common::DocumentLink);
            documents::scope(change.profile.as_deref(), change.id.as_deref())?;
            ensure!(
                change.document > 0 && (1..i64::MAX).contains(&change.revision),
                bad("Проверьте документ и версию")
            );
            repo.link_document(change)
        }
        "card_history" => repo.card_history(decode!(CardKey)),
        "card_save" => {
            let mut c = decode!(Card);
            if let Some(product) = &c.product {
                ensure!(
                    product.unit.as_deref().is_none_or(|v| required(v, 40)),
                    bad("Проверьте единицу измерения")
                );
                let total = workflow::product_cost(
                    product.quantity.as_deref(),
                    product.unit_kopecks,
                    product.parameters.as_deref(),
                    product.supplier.as_deref(),
                )?;
                if product.unit_kopecks.is_some() {
                    c.price_kopecks = total;
                }
            }
            ensure!(
                required(&c.title, 500)
                    && (valid_url(&c.url) || (c.url.is_empty() && c.id.starts_with("manual-")))
                    && c.decision_url.as_deref().is_none_or(valid_url),
                bad("Нужны название и полноценные HTTP(S)-ссылки без учётных данных")
            );
            ensure!(
                c.delivery_date.as_ref().is_none_or(|date| date.len() == 10
                    && chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()),
                bad("Проверьте дату доставки")
            );
            ensure!(
                c.stage != Stage::Completed || c.result.is_some(),
                bad("Укажите фактический результат договора")
            );
            if let Some(r) = &c.result {
                ensure!(
                    required(&r.summary, 4000) && r.evidence_url.as_deref().is_none_or(valid_url),
                    bad("Проверьте результат договора и ссылку")
                );
            }
            repo.save_card(c)
        }
        _ => Err(Fault::Missing.into()),
    }
}
type Db = Arc<Mutex<Box<dyn Repository>>>;
async fn request(
    State(db): State<Db>,
    Path(op): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let task = tokio::task::spawn_blocking(move || {
        let mut locked = db.lock().map_err(|_| anyhow::anyhow!("storage lock"))?;
        let source = headers
            .get("x-zakaz-source")
            .and_then(|s| s.to_str().ok())
            .unwrap_or("");
        handle_from(locked.as_mut(), &op, body, source)
    })
    .await;
    match task {
        Ok(Ok(v)) => (StatusCode::OK, Json(v)),
        Ok(Err(e)) if e.is::<Fault>() => {
            let code = match e.downcast_ref::<Fault>() {
                Some(Fault::Conflict) => StatusCode::CONFLICT,
                Some(Fault::Missing | Fault::MissingDocument) => StatusCode::NOT_FOUND,
                _ => StatusCode::BAD_REQUEST,
            };
            (code, Json(json!({"error":e.to_string()})))
        }
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Сбой локального хранилища"})),
        ),
    }
}
#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    if runtime::DESKTOP && env::args().nth(1).as_deref() == Some("--clear-local") {
        return cleanup::offline(
            &runtime::data_dir()?,
            serde_json::from_reader(std::io::stdin().lock())?,
        );
    }
    if env::args().nth(1).as_deref() == Some("health") {
        std::net::TcpStream::connect(if runtime::DESKTOP {
            runtime::STORE_BIND
        } else {
            "127.0.0.1:8081"
        })?;
        return Ok(());
    }
    let dir = runtime::data_dir()?;
    let repo = sqlite::Sqlite::open(dir.join("zakupki.sqlite3").to_str().context("Путь к БД")?)?;
    documents::discard_incomplete_uploads(&repo.0, &dir.join(documents::FILE_DIRECTORY))?;
    let db: Db = Arc::new(Mutex::new(Box::new(repo)));
    let app = Router::new()
        .route("/v1/{op}", post(request))
        .merge(documents::router())
        .layer(DefaultBodyLimit::max(24 * 1024 * 1024))
        .with_state(db);
    let app = runtime::internal(app)?.route("/health", get(|| async { "ok" }));
    axum::serve(
        tokio::net::TcpListener::bind(runtime::STORE_BIND).await?,
        app,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
