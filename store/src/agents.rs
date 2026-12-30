// The star selects an agent, independently of its instruction/model revision.
use super::{Fault, bad, sqlite::read_many};
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

pub fn init(db: &mut Connection) -> Result<()> {
    if db.table_exists(None, "main_agent")? {
        return Ok(());
    }
    let tx = db.transaction()?;
    tx.execute_batch(
        "CREATE TABLE main_agent (
            kind TEXT PRIMARY KEY NOT NULL CHECK(kind='agent'),
            name TEXT NOT NULL,
            FOREIGN KEY(kind,name) REFERENCES workspace_settings(kind,name) ON DELETE CASCADE
        );",
    )?;
    // Keep the user's own «Главный», including its exact prompt and model. An
    // explicit cleanup later deletes the selection and does not re-seed it.
    let name = "Главный";
    let agent = json!({
        "name": name, "revision": 1, "options": common::AgentOptions::default(),
        "prompt": "Проверь актуальность тендера, требования и сроки. Сверь позиции с документами и ценами поставщиков. Запиши в журнал расчёт, источники, риски и рекомендацию об участии. Отделяй оценки от подтверждённых затрат. Не отправляй оферту и не меняй статус договора."
    });
    tx.execute(
        "INSERT INTO workspace_settings(kind,name,revision,body) VALUES('agent',?1,1,?2)
         ON CONFLICT(kind,name) DO NOTHING",
        params![name, agent.to_string()],
    )?;
    tx.execute("INSERT INTO main_agent VALUES('agent',?1)", [name])?;
    tx.commit()?;
    Ok(())
}

pub fn select(db: &Connection, input: Value) -> Result<Value> {
    let key: common::AgentKey = serde_json::from_value(input).map_err(bad)?;
    let changed = db.execute(
        "INSERT INTO main_agent(kind,name)
         SELECT kind,name FROM workspace_settings WHERE kind='agent' AND name=?1 AND revision=?2
         ON CONFLICT(kind) DO UPDATE SET name=excluded.name",
        params![key.name, key.revision],
    )?;
    ensure!(changed == 1, Fault::Conflict);
    Ok(json!({"name":key.name}))
}

pub fn list(db: &Connection) -> Result<Value> {
    let items = read_many(db,
        "SELECT json_object('name',a.name,'revision',a.revision,
                    'model',json_extract(a.body,'$.model'),'options',json_extract(a.body,'$.options'),
                    'main',json(CASE WHEN m.name IS NULL THEN 'false' ELSE 'true' END))
         FROM workspace_settings a LEFT JOIN main_agent m USING(kind,name)
         WHERE a.kind='agent' ORDER BY a.name", [])?;
    Ok(json!({"items":items}))
}
