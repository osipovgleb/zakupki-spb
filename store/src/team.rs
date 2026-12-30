// Personal notes are visible only to the editor. Agent queries never load their text.
use super::{Fault, bad, required, sqlite::read_many, valid_key};
use anyhow::{Result, ensure};
use chrono::NaiveDateTime;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    note: Option<i64>,
    revision: u32,
    text: String,
    state: String,
    reminder: Option<String>,
    private: bool,
    profile: Option<String>,
    id: Option<String>,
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
    match (&n.profile, &n.id) {
        (Some(profile), Some(id)) => ensure!(
            valid_key(profile)
                && valid_key(id)
                && db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM research WHERE profile=?1 AND purchase=?2)",
                    params![profile, id],
                    |r| r.get::<_, bool>(0)
                )?,
            Fault::Missing
        ),
        (None, None) => (),
        _ => return Err(bad("Выберите исследование").into()),
    }
    let values = params![n.text, n.state, n.reminder, n.private, n.profile, n.id];
    let note = if let Some(key) = n.note {
        ensure!(n.revision < u32::MAX, Fault::Conflict);
        let changed=db.execute("UPDATE notes SET text=?1,state=?2,reminder=?3,private=?4,profile=?5,purchase=?6,
            revision=revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE note=?7 AND revision=?8",
            params![n.text,n.state,n.reminder,n.private,n.profile,n.id,key,n.revision])?;
        ensure!(changed == 1, Fault::Conflict);
        key
    } else {
        ensure!(n.revision == 0, Fault::Conflict);
        db.execute("INSERT INTO notes(revision,text,state,reminder,private,profile,purchase) VALUES(1,?1,?2,?3,?4,?5,?6)",values)?;
        db.last_insert_rowid()
    };
    Ok(json!({"note":note,"revision":n.revision+1}))
}

fn fold(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

fn list(db: &Connection, v: Value, editor: bool) -> Result<Value> {
    let q: common::NotesSearch = serde_json::from_value(v).map_err(bad)?;
    ensure!(
        q.query.chars().count() <= 300
            && q.profile.as_deref().is_none_or(valid_key)
            && q.id.as_deref().is_none_or(valid_key)
            && (q.id.is_none() || q.profile.is_some()),
        bad("Проверьте запрос и профиль заметки")
    );
    let query = fold(&q.query);
    let mut stmt=db.prepare("SELECT json_object('note',note,'revision',revision,'text',text,'state',state,
        'reminder',reminder,'private',json(iif(private,'true','false')),'profile',profile,'id',purchase,'updated_at',updated_at)
        FROM notes WHERE (private=0 OR ?1) AND (?2 IS NULL OR profile IS NULL OR profile=?2)
        AND (?3 IS NULL OR purchase IS NULL OR purchase=?3)
        ORDER BY state='done',updated_at DESC,note DESC")?;
    let mut rows = stmt.query(params![editor, q.profile, q.id])?;
    let mut offset = q.offset;
    let mut items = vec![];
    let mut next = None;
    let limit = if editor { 100 } else { 20 };
    while let Some(row) = rows.next()? {
        let n: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        let text = fold(n["text"].as_str().unwrap_or_default());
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
        items.push(n);
    }
    Ok(json!({"items":items,"next_offset":next}))
}

pub fn execute(db: &Connection, op: &str, v: Value) -> Result<Value> {
    match op {
        "note_save" => save(db, serde_json::from_value(v).map_err(bad)?),
        "notes_search" | "notes_board" => list(db, v, op == "notes_board"),
        "note_delete" => {
            let changed = db.execute(
                "DELETE FROM notes WHERE note=?1 AND revision=?2",
                params![v["note"].as_i64(), v["revision"].as_i64()],
            )?;
            ensure!(changed == 1, Fault::Conflict);
            Ok(json!({"ok":true}))
        }
        "knowledge_get" | "knowledge_save" => {
            if op == "knowledge_save" {
                let interests = v["interests"]
                    .as_str()
                    .ok_or_else(|| bad("Укажите интересы"))?;
                let rules = v["rules"].as_str().ok_or_else(|| bad("Укажите условия"))?;
                ensure!(
                    interests.chars().count() <= 8000 && rules.chars().count() <= 8000,
                    bad("До 8000 знаков в каждом поле")
                );
                let changed=db.execute("UPDATE knowledge SET revision=revision+1,interests=?1,rules=?2 WHERE revision=?3",
                    params![interests.trim(),rules.trim(),v["revision"].as_i64()])?;
                ensure!(changed == 1, Fault::Conflict);
            }
            Ok(db.query_row("SELECT interests,rules,revision FROM knowledge",[],|r|Ok(json!({
                "interests":r.get::<_,String>(0)?,"rules":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?
            })))?)
        }
        "visit_read" => {
            let cursor = v["cursor"]
                .as_i64()
                .filter(|n| *n >= 0)
                .ok_or_else(|| bad("Выберите сводку"))?;
            db.execute("DELETE FROM changes_since_visit WHERE seq<=?1", [cursor])?;
            Ok(json!({"ok":true}))
        }
        "visit_summary" => {
            let items=read_many(db,"SELECT json_object('seq',max(e.seq),'profile',coalesce(e.profile,l.profile),'id',coalesce(e.purchase,l.purchase),
              'kind',e.kind,'thread',e.thread,'at',e.recorded_at)
              FROM changes_since_visit e LEFT JOIN chats c ON c.thread=e.thread
              LEFT JOIN kanzo_links l ON l.task=c.task
              GROUP BY e.profile,e.purchase,e.thread,e.kind ORDER BY max(e.seq) DESC",[])?;
            let cursor = items.first().and_then(|i| i["seq"].as_i64()).unwrap_or(0);
            Ok(json!({"cursor":cursor,"items":items}))
        }
        _ => Err(Fault::Missing.into()),
    }
}
