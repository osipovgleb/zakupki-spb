// A public procedure has one workspace identity. The journal, Kanzo placements,
// documents and conversations all use that card, even if it was saved earlier.
use crate::{bad, purchases, required, sqlite::insert_card, valid_url};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS tender_cards (
            profile TEXT NOT NULL, purchase TEXT NOT NULL, body TEXT NOT NULL CHECK(json_valid(body)),
            PRIMARY KEY(profile,purchase),
            FOREIGN KEY(profile,purchase) REFERENCES purchase_identities(profile,purchase) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS research_transfers (
            source_key TEXT PRIMARY KEY, project TEXT NOT NULL,
            FOREIGN KEY(source_key,project) REFERENCES purchase_boards(source_key,project) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS feed_exclusions (
            purchase TEXT PRIMARY KEY, body TEXT NOT NULL CHECK(json_valid(body))
        );"
    )?;
    Ok(())
}

pub fn take(db: &mut Connection, v: Value) -> Result<Value> {
    let profile = v["profile"]
        .as_str()
        .ok_or_else(|| bad("Нет рабочей области"))?;
    let id = v["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| bad("Неверный номер процедуры"))?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let body: String = tx
        .query_row(
            "SELECT f.value FROM feed,json_each(feed.payload,'$.rows') f
        WHERE json_extract(f.value,'$.id')=?1 AND ?1 NOT IN (SELECT purchase FROM feed_exclusions)",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| bad("Тендер покинул ленту или исключён из проверки"))?;
    let row: Value = serde_json::from_str(&body)?;
    let source = format!("estore:{id}");
    let known:Option<String>=tx.query_row("SELECT i.purchase FROM purchase_identities i
        LEFT JOIN kanzo_links l ON l.profile=i.profile AND l.purchase=i.purchase AND l.project='zakupki'
        WHERE i.profile=?1 AND i.source_key=?2 ORDER BY l.task IS NULL,l.task,i.purchase LIMIT 1",params![profile,source],|r|r.get(0)).optional()?;
    let key = if let Some(key) = known {
        key
    } else {
        let url = row["detail_url"].as_str().unwrap_or_default();
        let title = row["title"].as_str().unwrap_or_default();
        ensure!(
            valid_url(url) && purchases::source_key(url, id) == source && required(title, 12000),
            bad("Проверьте ссылку и название тендера")
        );
        insert_card(
            &tx,
            serde_json::from_value(json!({"profile":profile,"id":id,"revision":0,
            "stage":"inbox","title":title.chars().take(500).collect::<String>(),"url":url,"decision":""}))?,
        )?;
        id.to_owned()
    };
    tx.execute(
        "INSERT OR IGNORE INTO tender_cards(profile,purchase,body) VALUES(?1,?2,?3)",
        params![profile, key, body],
    )?;
    tx.commit()?;
    Ok(
        json!({"id":key,"number":row["number"],"deadline":row["deadline"],"max_sum":row["max_sum"],"customer":row["customer"]}),
    )
}

pub fn get(db: &Connection, profile: &str, id: &str) -> Result<Option<Value>> {
    let row: Option<String> = db
        .query_row(
            "SELECT body FROM tender_cards WHERE profile=?1 AND purchase=?2",
            params![profile, id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(row.map(|s| serde_json::from_str(&s)).transpose()?)
}
