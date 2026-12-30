use super::{Fault, bad, required, valid_key, valid_url};
use anyhow::{Result, ensure};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Text,
    Number,
    Date,
    Checkbox,
    Url,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Field {
    id: String,
    title: String,
    kind: Kind,
    visible: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    revision: u32,
    hidden: Vec<String>,
    fields: Vec<Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    revision: u32,
    values: Map<String, Value>,
}

fn layout(db: &Connection, board: &str) -> Result<Layout> {
    let entry: Option<(u32, String)> = db
        .query_row(
            "SELECT revision,body FROM board_field_settings WHERE board=?1",
            [board],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match entry {
        None => Ok(Layout::default()),
        Some((revision, body)) => {
            let mut data: Layout = serde_json::from_str(&body)?;
            data.revision = revision;
            Ok(data)
        }
    }
}

fn valid_value(value: &Value, kind: Kind) -> bool {
    match kind {
        Kind::Number => value.as_f64().is_some_and(|n| n.is_finite()),
        Kind::Checkbox => value.is_boolean(),
        Kind::Date => value
            .as_str()
            .is_some_and(|s| s.len() == 10 && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()),
        Kind::Text => value.as_str().is_some_and(|s| required(s, 4000)),
        Kind::Url => value.as_str().is_some_and(valid_url),
    }
}

const BOARDS: [&str; 3] = ["research", "notes", "purchases"];

pub fn execute(db: &Connection, op: &str, mut args: Value) -> Result<Value> {
    if op == "board_field_layouts" {
        let mut result = Map::new();
        for board in BOARDS {
            result.insert(board.into(), json!(layout(db, board)?));
        }
        return Ok(Value::Object(result));
    }
    let board = args["board"]
        .as_str()
        .filter(|s| BOARDS.contains(s))
        .ok_or_else(|| bad("Выберите доску"))?
        .to_owned();
    let current = layout(db, &board)?;
    if op == "board_field_layout_save" {
        let mut next: Layout = serde_json::from_value(args["layout"].take()).map_err(bad)?;
        ensure!(next.revision == current.revision, Fault::Conflict);
        ensure!(
            next.fields.len() <= 24
                && next.hidden.len() <= 24
                && next.hidden.iter().all(|id| valid_key(id)),
            bad("Проверьте настройки полей")
        );
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for field in &mut next.fields {
            field.title = field.title.trim().to_owned();
            ensure!(
                valid_key(&field.id)
                    && required(&field.title, 80)
                    && ids.insert(field.id.as_str())
                    && names.insert(field.title.to_lowercase()),
                bad("Каждому полю нужно отдельное имя длиной до 80 знаков")
            );
        }
        ensure!(
            current.fields.iter().all(|old| next
                .fields
                .iter()
                .any(|field| field.id == old.id && field.kind == old.kind)),
            bad("Существующее поле можно переименовать или скрыть")
        );
        next.revision = next.revision.checked_add(1).ok_or(Fault::Conflict)?;
        let changed = db.execute(
            "INSERT INTO board_field_settings(board,revision,body) VALUES(?1,?2,?3)
             ON CONFLICT(board) DO UPDATE SET revision=excluded.revision,body=excluded.body
             WHERE board_field_settings.revision=?4",
            params![
                board,
                next.revision,
                serde_json::to_string(&next)?,
                current.revision
            ],
        )?;
        ensure!(changed == 1, Fault::Conflict);
        return Ok(json!(next));
    }
    if op == "board_field_values" {
        let records: Vec<String> = serde_json::from_value(args["records"].take()).map_err(bad)?;
        ensure!(
            records.len() <= 100 && records.iter().all(|record| valid_key(record)),
            bad("Укажите до 100 записей")
        );
        let mut statement = db.prepare(
            "SELECT record,revision,body FROM board_field_values
             WHERE board=?1 AND record IN (SELECT value FROM json_each(?2))",
        )?;
        let mut rows = statement.query(params![board, serde_json::to_string(&records)?])?;
        let mut entries = Map::new();
        while let Some(row) = rows.next()? {
            let values: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
            entries.insert(
                row.get::<_, String>(0)?,
                json!({"revision":row.get::<_, u32>(1)?,"values":values}),
            );
        }
        let fields = json!(current.fields);
        return Ok(json!({"fields":fields,"entries":entries}));
    }
    ensure!(op == "board_field_values_save", Fault::Missing);
    let record = args["record"]
        .as_str()
        .filter(|s| valid_key(s))
        .ok_or_else(|| bad("Выберите карточку"))?
        .to_owned();
    if board == "notes" {
        ensure!(
            record
                .parse::<i64>()
                .is_ok_and(|id| id > 0 && id.to_string() == record),
            bad("Нужен номер заметки")
        );
    }
    let sql = match board.as_str() {
        "notes" => "SELECT EXISTS(SELECT 1 FROM notes WHERE note=?1)",
        "research" => "SELECT EXISTS(SELECT 1 FROM research WHERE purchase=?1 AND profile=?2)",
        _ => "SELECT EXISTS(SELECT 1 FROM cards WHERE purchase=?1 AND profile=?2)",
    };
    let exists = if board == "notes" {
        db.query_row(sql, [&record], |row| row.get::<_, bool>(0))?
    } else {
        db.query_row(sql, params![record, common::WORKSPACE_SCOPE], |row| {
            row.get::<_, bool>(0)
        })?
    };
    ensure!(exists, Fault::Missing);
    let edit: Entry = serde_json::from_value(args["entry"].take()).map_err(bad)?;
    ensure!(
        edit.values.iter().all(|(id, value)| current
            .fields
            .iter()
            .any(|field| field.id == *id && valid_value(value, field.kind))),
        bad("Проверьте типы значений полей")
    );
    let revision = edit.revision.checked_add(1).ok_or(Fault::Conflict)?;
    let content = serde_json::to_string(&edit.values)?;
    ensure!(
        content.len() <= 48 * 1024,
        bad("Сократите значения полей до 48 КБ")
    );
    let changed = if edit.revision == 0 {
        db.execute(
            "INSERT INTO board_field_values(board,record,revision,body) VALUES(?1,?2,1,?3) ON CONFLICT DO NOTHING",
            params![board, record, content],
        )?
    } else {
        db.execute(
            "UPDATE board_field_values SET revision=?3,body=?4 WHERE board=?1 AND record=?2 AND revision=?5",
            params![board, record, revision, content, edit.revision],
        )?
    };
    ensure!(changed == 1, Fault::Conflict);
    Ok(json!({"revision":revision,"values":edit.values}))
}
