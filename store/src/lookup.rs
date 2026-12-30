//! Local cross-profile search. The metadata projection never loads attachment bytes.
//! SQLite's built-in lower() folds ASCII only, so match Cyrillic in Rust.
use anyhow::Result;
use common::{SearchKind, WorkspaceSearch};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

const PAGE: usize = 30;
const SUPPLIERS: &str = "
    SELECT json_object('profile',profile,'supplier',json_extract(body,'$.name'),
           'preferences',json_extract(body,'$.preferences'))
    FROM profiles WHERE ?1 IS NULL OR profile=?1 ORDER BY profile";
const PRICES: &str = "
    SELECT json_set(i.body,'$.profile',i.profile,'$.supplier',json_extract(p.body,'$.name'))
    FROM prices i JOIN profiles p USING(profile)
    WHERE ?1 IS NULL OR i.profile=?1 ORDER BY i.profile,i.sku";
const CURRENT: &str = "
    FROM cards c JOIN profiles p USING(profile)
    LEFT JOIN kanzo_links l ON l.profile=c.profile AND l.purchase=c.purchase AND l.project='zakupki'";
const LATEST: &str = "
    WHERE (?1 IS NULL OR c.profile=?1) AND c.revision=(
        SELECT max(n.revision) FROM cards n
        WHERE n.profile=c.profile AND n.purchase=c.purchase)";
const FIELDS: &str = "
    'profile',c.profile,'supplier',json_extract(p.body,'$.name'),'id',c.purchase,'task',l.task,
    'title',json_extract(c.body,'$.title'),'url',json_extract(c.body,'$.url'),'stage',c.stage,
    'decision',json_extract(c.body,'$.decision'),'decision_url',json_extract(c.body,'$.decision_url'),
    'summary',json_extract(c.body,'$.result.summary'),'evidence_url',json_extract(c.body,'$.result.evidence_url')";

fn folded(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

fn group(db: &Connection, sql: &str, q: &WorkspaceSearch, words: &[String]) -> Result<Value> {
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query(params![q.profile])?;
    let mut skip = q.offset;
    let mut items = Vec::new();
    let mut next = None;
    while let Some(row) = rows.next()? {
        let mut item: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        let stage = match item["stage"].as_str() {
            Some("inbox") => "входящие",
            Some("review") => "оценка",
            Some("bid") => "участвуем",
            Some("submitted") => "оферта подана",
            Some("won") => "выиграли",
            Some("executing") => "исполнение",
            Some("completed") => "выполнено",
            Some("skipped") => "пропускаем",
            Some("lost") => "не выиграли",
            _ => "",
        };
        let kind = match item["kind"].as_str() {
            Some("contract") => "договор",
            Some("annex") => "приложение допсоглашение",
            Some("act") => "акт",
            Some("invoice") => "счёт",
            Some("other") => "другой документ",
            _ => "",
        };
        if !words.is_empty() {
            let mut text = format!("{stage} {kind}");
            for value in item.as_object().unwrap().values().filter_map(Value::as_str) {
                text.push(' ');
                text.push_str(value);
            }
            let text = folded(&text);
            if !words.iter().all(|word| text.contains(word)) {
                continue;
            }
        }
        if skip > 0 {
            skip -= 1;
            continue;
        }
        if items.len() == PAGE {
            next = Some(q.offset.saturating_add(PAGE as u32));
            break;
        }
        // Only return concise previews. Full records come from the revision-aware APIs.
        for field in ["preferences", "decision", "summary"] {
            if let Some(s) = item[field].as_str() {
                item[field] = Value::String(s.chars().take(160).collect());
            }
        }
        items.push(item);
    }
    Ok(json!({"items":items,"next_offset":next}))
}

pub fn search(db: &Connection, q: &WorkspaceSearch) -> Result<Value> {
    use SearchKind::*;
    let words: Vec<_> = q.query.split_whitespace().map(folded).collect();
    let purchases = format!(
        "SELECT json_object({FIELDS}) {CURRENT} {LATEST}
        ORDER BY c.recorded_at DESC,c.profile,c.purchase"
    );
    // A contract may already have a result or be in progress before the first attachment.
    let contracts = format!(
        "SELECT json_object({FIELDS},'document',d.document,'kind',d.kind,
        'filename',d.filename,'date',coalesce(d.recorded_at,c.recorded_at))
        {CURRENT} LEFT JOIN contract_documents d ON d.profile=c.profile AND d.purchase=c.purchase
        {LATEST} AND (d.document IS NOT NULL OR c.stage IN ('won','executing','completed')
            OR json_extract(c.body,'$.result.summary') IS NOT NULL)
        ORDER BY coalesce(d.recorded_at,c.recorded_at) DESC,d.document DESC,c.profile,c.purchase"
    );
    let mut out = json!({});
    for (kind, key, sql) in [
        (Purchases, "purchases", purchases.as_str()),
        (Contracts, "contracts", contracts.as_str()),
        (Suppliers, "suppliers", SUPPLIERS),
        (Prices, "prices", PRICES),
    ] {
        if q.kind == All || q.kind == kind {
            out[key] = group(db, sql, q, &words)?;
        }
    }
    Ok(out)
}
