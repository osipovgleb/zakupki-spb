// Notes are available to agents and can be scoped by their purchase links.
use super::{Fault, bad, required, valid_key};
use anyhow::{Result, ensure};
use chrono::NaiveDateTime;
use common::{CardKey, KnowledgeEdit};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    note: Option<i64>,
    revision: u32,
    text: String,
    state: String,
    reminder: Option<String>,
    profile: Option<String>,
    id: Option<String>,
    purchases: Option<Vec<CardKey>>,
}

fn save(db: &Connection, mut n: Note) -> Result<Value> {
    n.text = n.text.trim().to_owned();
    ensure!(
        required(&n.text, 4000) && matches!(n.state.as_str(), "inbox" | "later" | "done"),
        bad("Введите заметку до 4000 знаков и выберите колонку")
    );
    if let Some(s) = &n.reminder {
        ensure!(
            s.len() == 16 && NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").is_ok(),
            bad("Укажите дату и время по Москве")
        );
    }
    let requested = match (n.purchases, n.profile, n.id) {
        (Some(links), None, None) => links,
        (None, Some(profile), Some(id)) => vec![CardKey { profile, id }],
        (None, None, None) => vec![],
        _ => return Err(bad("Проверьте список закупок заметки").into()),
    };
    ensure!(
        requested.len() <= 100,
        bad("К заметке можно привязать до 100 закупок")
    );
    let tx = db.unchecked_transaction()?;
    let mut links = Vec::new();
    let mut sources = HashSet::new();
    for mut link in requested {
        if !cfg!(test) || link.profile.is_empty() {
            link.profile = common::WORKSPACE_SCOPE.to_owned();
        }
        ensure!(
            valid_key(&link.profile) && valid_key(&link.id),
            bad("Проверьте ключ закупки")
        );
        let source = tx
            .query_row(
                "SELECT source_key FROM purchase_identities WHERE profile=?1 AND purchase=?2",
                params![link.profile, link.id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .ok_or(Fault::Missing)?;
        if sources.insert(source) {
            links.push(link);
        }
    }
    let note = if let Some(key) = n.note {
        ensure!(
            !tx.query_row(
                "SELECT ?1 IN (SELECT note FROM cancelled_notes)",
                [key],
                |r| r.get::<_, bool>(0)
            )?,
            bad("Сначала верните задачу из архива")
        );
        ensure!(n.revision < u32::MAX, Fault::Conflict);
        let changed=tx.execute("UPDATE notes SET text=?1,state=?2,reminder=?3,
            position=CASE WHEN state=?2 THEN position ELSE 0 END,
            revision=revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE note=?4 AND revision=?5",
            params![n.text,n.state,n.reminder,key,n.revision])?;
        ensure!(changed == 1, Fault::Conflict);
        tx.execute("DELETE FROM note_purchases WHERE note=?1", [key])?;
        key
    } else {
        ensure!(n.revision == 0, Fault::Conflict);
        tx.execute(
            "INSERT INTO notes(revision,text,state,reminder) VALUES(1,?1,?2,?3)",
            params![n.text, n.state, n.reminder],
        )?;
        tx.last_insert_rowid()
    };
    for link in &links {
        tx.execute(
            "INSERT INTO note_purchases(note,profile,purchase) VALUES(?1,?2,?3)",
            params![note, link.profile, link.id],
        )?;
    }
    tx.execute("DELETE FROM personal_tasks WHERE note=?1 AND NOT EXISTS(
        SELECT 1 FROM note_purchases l WHERE l.note=?1 AND l.profile=personal_tasks.profile AND l.purchase=personal_tasks.purchase)",[note])?;
    tx.commit()?;
    Ok(json!({"note":note,"revision":n.revision+1,"purchases":links}))
}

#[derive(Deserialize)]
struct NoteRevision {
    note: i64,
    revision: u32,
}

#[derive(Deserialize)]
struct NoteMove {
    items: Vec<NoteRevision>,
    state: String,
    before: Option<i64>,
}

fn move_notes(db: &Connection, change: NoteMove) -> Result<Value> {
    let moved: HashSet<_> = change.items.iter().map(|item| item.note).collect();
    ensure!(
        !moved.is_empty()
            && moved.len() == change.items.len()
            && matches!(change.state.as_str(), "inbox" | "later" | "done"),
        bad("Выберите заметки и колонку")
    );
    let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
    let mut order = {
        let mut stmt = tx.prepare(
            "SELECT note FROM notes WHERE state=?1 ORDER BY position,updated_at DESC,note DESC",
        )?;
        stmt.query_map([&change.state], |row| row.get::<_, i64>(0))?
            .filter(|id| !id.as_ref().is_ok_and(|id| moved.contains(id)))
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let index = match change.before {
        Some(before) => order
            .iter()
            .position(|id| *id == before)
            .ok_or(Fault::Conflict)?,
        None => order.len(),
    };
    for item in &change.items {
        tx.execute("DELETE FROM archived_notes WHERE note=?1", [item.note])?;
        ensure!(
            !tx.query_row(
                "SELECT ?1 IN (SELECT note FROM cancelled_notes)",
                [item.note],
                |row| row.get::<_, bool>(0)
            )?,
            bad("Задача в архиве вместе с тендером. Сначала верните тендер.")
        );
        let updated = tx.execute(
            "UPDATE notes SET state=?1, reminder=CASE WHEN ?1='inbox' THEN NULL ELSE reminder END,
             revision=revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE note=?2 AND revision=?3 AND revision<4294967295 AND note NOT IN (SELECT note FROM cancelled_notes)",
            params![change.state, item.note, item.revision],
        )?;
        ensure!(updated == 1, Fault::Conflict);
    }
    order.splice(index..index, change.items.iter().map(|item| item.note));
    for (index, id) in order.into_iter().enumerate() {
        tx.execute(
            "UPDATE notes SET position=?1 WHERE note=?2 AND position!=?1",
            params![i64::try_from(index)? + 1, id],
        )?;
    }
    tx.commit()?;
    Ok(json!({"ok":true}))
}

fn fold(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

fn list(db: &Connection, v: Value, editor: bool) -> Result<Value> {
    let mut v = v;
    let archived =
        editor && v.as_object_mut().and_then(|o| o.remove("archived")) == Some(json!(true));
    let q: common::NotesSearch = serde_json::from_value(v).map_err(bad)?;
    ensure!(
        q.query.chars().count() <= 300
            && q.profile.as_deref().is_none_or(valid_key)
            && q.id.as_deref().is_none_or(valid_key)
            && (q.id.is_none() || q.profile.is_some()),
        bad("Проверьте текст поиска и идентификатор закупки")
    );
    let query = fold(&q.query);
    let mut stmt=db.prepare("SELECT json_object('note',n.note,'revision',n.revision,'text',n.text,'state',n.state,
        'reminder',n.reminder,'updated_at',n.updated_at,'manual_archive',EXISTS(SELECT 1 FROM archived_notes z WHERE z.note=n.note),'priority',p.priority,'blocking',p.blocking,'task_key',p.task_key,
        'tender_id',p.purchase,'reason',ctx.reason,'actor',json(ctx.actor),
        'purchases',json(CASE WHEN ?1 OR ?2 IS NULL THEN
            (SELECT json_group_array(json_object('profile',l.profile,'id',l.purchase,'source_key',i.source_key))
             FROM note_purchases l JOIN purchase_identities i USING(profile,purchase) WHERE l.note=n.note)
            ELSE (SELECT json_group_array(json_object('profile',s.profile,'id',s.purchase))
             FROM note_purchase_scope s WHERE s.note=n.note AND s.profile=?2 AND (?3 IS NULL OR s.purchase=?3)) END))
        FROM notes n LEFT JOIN personal_tasks p USING(note) LEFT JOIN task_context ctx USING(note) WHERE (n.note IN (SELECT note FROM cancelled_notes))=?4 AND (?2 IS NULL
            OR NOT EXISTS(SELECT 1 FROM note_purchases l WHERE l.note=n.note)
            OR EXISTS(SELECT 1 FROM note_purchase_scope s WHERE s.note=n.note AND s.profile=?2 AND (?3 IS NULL OR s.purchase=?3)))
        ORDER BY state='done',CASE WHEN ?1 THEN position END,n.updated_at DESC,n.note DESC")?;
    let mut rows = stmt.query(params![editor, q.profile, q.id, archived])?;
    let mut offset = q.offset;
    let mut items = vec![];
    let mut next = None;
    let limit = if editor { 100 } else { 20 };
    while let Some(row) = rows.next()? {
        let mut n: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        let text = fold(&format!(
            "{} {}",
            n["text"].as_str().unwrap_or_default(),
            n["reason"].as_str().unwrap_or_default()
        ));
        if !query.split_whitespace().all(|s| text.contains(s)) {
            continue;
        }
        if offset > 0 {
            offset -= 1;
            continue;
        }
        if items.len() == limit {
            next = Some(q.offset.saturating_add(limit as u32));
            break;
        }
        // Older readers expect the single-link fields when there is one matching link.
        if n["purchases"]
            .as_array()
            .is_some_and(|links| links.len() == 1)
        {
            n["profile"] = n["purchases"][0]["profile"].clone();
            n["id"] = n["purchases"][0]["id"].clone();
        }
        items.push(n);
    }
    Ok(json!({"items":items,"next_offset":next}))
}

const KNOWLEDGE_FIELDS: &str = "json_object('knowledge',knowledge,'revision',revision,'code',code,
    'title',title,'description',description)";

fn list_knowledge(db: &Connection, query: common::KnowledgeQuery) -> Result<Value> {
    const PAGE: u32 = 30;
    ensure!(
        query.query.chars().count() <= 300,
        bad("Введите запрос до 300 знаков")
    );
    let sql = format!(
        "SELECT {KNOWLEDGE_FIELDS} FROM knowledge_entries WHERE (?1 IS NULL OR code=?1)
        ORDER BY knowledge DESC"
    );
    let search = fold(&query.query);
    let words: Vec<_> = search.split_whitespace().collect();
    let mut stmt = db.prepare(&sql)?;
    let mut rows = stmt.query([query.code])?;
    let mut skip = query.offset;
    let mut items = Vec::new();
    let mut next = None;
    while let Some(row) = rows.next()? {
        let item: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        if !words.is_empty() {
            let text = ["title", "code", "description"]
                .map(|key| item[key].as_str().unwrap_or_default())
                .join(" ");
            let text = fold(&text);
            if !words.iter().all(|word| text.contains(word)) {
                continue;
            }
        }
        if skip > 0 {
            skip -= 1;
            continue;
        }
        if items.len() == PAGE as usize {
            next = Some(query.offset.saturating_add(PAGE));
            break;
        }
        items.push(item);
    }
    Ok(json!({"items":items,"next_offset":next}))
}

fn latin_code(title: &str) -> String {
    const LETTERS: &str = "абвгдеёжзийклмнопрстуфхцчшщъыьэюя";
    const LATIN: [&str; 33] = [
        "a", "b", "v", "g", "d", "e", "yo", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r",
        "s", "t", "u", "f", "kh", "ts", "ch", "sh", "shch", "", "y", "", "e", "yu", "ya",
    ];
    let mut code = String::new();
    let mut separator = false;
    for c in title.to_lowercase().chars() {
        let latin = if c.is_ascii_alphanumeric() {
            code.extend(separator.then_some('-'));
            code.push(c);
            separator = false;
            continue;
        } else if let Some(index) = LETTERS.chars().position(|russian| russian == c) {
            LATIN[index]
        } else {
            separator = !code.is_empty();
            continue;
        };
        if !latin.is_empty() {
            code.extend(separator.then_some('-'));
            code.push_str(latin);
            separator = false;
        }
    }
    if code.is_empty() {
        "znanie".into()
    } else {
        code.chars()
            .take(60)
            .collect::<String>()
            .trim_end_matches('-')
            .to_owned()
    }
}

fn save_knowledge(db: &Connection, edit: KnowledgeEdit) -> Result<Value> {
    let title = edit.title.trim();
    let description = edit.description.trim();
    ensure!(
        required(title, 120) && required(description, 8000),
        bad("Введите название до 120 знаков и описание до 8000 знаков")
    );
    ensure!(edit.revision < u32::MAX, Fault::Conflict);
    let manual = edit
        .code
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let exists = |code: &str| {
        tx.query_row("SELECT EXISTS(SELECT 1 FROM knowledge_entries WHERE code=?1 AND (?2 IS NULL OR knowledge!=?2))",
            params![code,edit.knowledge],|r|r.get::<_,bool>(0))
    };
    let code = if manual.is_empty() {
        let base = latin_code(title);
        let mut code = base.clone();
        let mut suffix = 2;
        while exists(&code)? {
            code = format!("{base}-{suffix}");
            suffix += 1;
        }
        code
    } else {
        ensure!(
            manual.len() <= 80
                && manual
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && manual
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            bad("Латинское название может содержать латинские буквы, цифры, дефис и подчёркивание")
        );
        ensure!(!exists(&manual)?, bad("Латинское название уже занято"));
        manual
    };
    let id = if let Some(id) = edit.knowledge {
        let rows = tx.execute(
            "UPDATE knowledge_entries SET code=?1,title=?2,description=?3,revision=revision+1
            WHERE knowledge=?4 AND revision=?5",
            params![code, title, description, id, edit.revision],
        )?;
        ensure!(rows == 1, Fault::Conflict);
        id
    } else {
        ensure!(edit.revision == 0, Fault::Conflict);
        tx.execute(
            "INSERT INTO knowledge_entries(code,title,description) VALUES(?1,?2,?3)",
            params![code, title, description],
        )?;
        tx.last_insert_rowid()
    };
    tx.commit()?;
    Ok(
        json!({"knowledge":id,"revision":edit.revision+1,"code":code,"title":title,"description":description}),
    )
}

// The store mutex covers both this check and the write. A generic note edit must
// never detach a blocking question, acknowledge it, or erase the owner's answer.
fn check_note_access(db: &Connection, v: &Value) -> Result<()> {
    let via_mcp: bool = db.query_row(
        "SELECT coalesce(json_extract(actor,'$.kind') IN ('mcp','agent'),0) FROM request_author",
        [], |r| r.get(0)
    )?;
    if via_mcp {
        ensure!(v["state"] != "done", bad("Выполнение отмечает владелец"));
        let mut check = db.prepare(
            "SELECT EXISTS(SELECT 1 FROM notes n LEFT JOIN personal_tasks p USING(note)
             WHERE n.note=?1 AND (p.note IS NOT NULL OR n.state='done'))"
        )?;
        for item in std::iter::once(v).chain(v["items"].as_array().into_iter().flatten()) {
            if let Some(note) = item["note"].as_i64() {
                ensure!(!check.query_row([note], |r| r.get::<_, bool>(0))?,
                    bad("Изменить личную задачу тендера или выполненную задачу может только владелец"));
            }
        }
    }
    Ok(())
}

pub fn execute(db: &Connection, op: &str, v: Value) -> Result<Value> {
    if matches!(op, "note_save" | "note_move" | "note_delete" | "archive_note") {
        check_note_access(db, &v)?;
    }
    match op {
        "agents" => super::agents::list(db),
        "agent_main" => super::agents::select(db, v),
        "board_field_layouts"
        | "board_field_layout_save"
        | "board_field_values"
        | "board_field_values_save" => super::board_fields::execute(db, op, v),
        "purchase_groups" => super::purchases::groups(db, v),
        "purchase_board_add" | "purchase_board_remove" | "purchase_board_clear" => {
            super::purchases::membership(db, op, v)
        }
        "archive_list" | "archive_task" | "archive_note" => super::workflow::archive(db, op, v),
        "note_save" => save(db, serde_json::from_value(v).map_err(bad)?),
        "note_move" => move_notes(db, serde_json::from_value(v).map_err(bad)?),
        "notes_search" | "notes_board" => list(db, v, op == "notes_board"),
        "note_delete" => {
            let changed = db.execute(
                "DELETE FROM notes WHERE note=?1 AND revision=?2",
                params![v["note"].as_i64(), v["revision"].as_i64()],
            )?;
            ensure!(changed == 1, Fault::Conflict);
            Ok(json!({"ok":true}))
        }
        "knowledge_get" => list_knowledge(db, serde_json::from_value(v).map_err(bad)?),
        "knowledge_save" => save_knowledge(db, serde_json::from_value(v).map_err(bad)?),
        _ => Err(Fault::Missing.into()),
    }
}
