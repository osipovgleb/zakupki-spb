//! Local workspace search. The metadata projection never loads attachment bytes.
//! SQLite's built-in lower() folds ASCII only, so match Cyrillic in Rust.
use std::collections::HashSet;

use anyhow::Result;
use common::{SearchKind, WorkspaceSearch};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

const PAGE: usize = 30;
const PRICES: &str = "
    SELECT i.body FROM prices i
    WHERE ?1 IS NULL OR i.profile=?1 ORDER BY i.profile,i.sku";
const CURRENT: &str = "
    FROM cards c
    JOIN purchase_identities i ON i.profile=c.profile AND i.purchase=c.purchase
    LEFT JOIN purchase_primary l ON l.source_key=i.source_key";
const LATEST: &str = "
    WHERE (?1 IS NULL OR c.profile=?1) AND c.revision=(
        SELECT max(n.revision) FROM cards n
        WHERE n.profile=c.profile AND n.purchase=c.purchase)";
const FIELDS: &str = "
    'profile',c.profile,'id',c.purchase,'task',l.task,'source_key',i.source_key,
    'product',json_extract(c.body,'$.product'),'plan',json_extract(c.body,'$.plan'),'title',json_extract(c.body,'$.title'),'url',json_extract(c.body,'$.url'),'stage',c.stage,
    'decision',json_extract(c.body,'$.decision'),'decision_url',json_extract(c.body,'$.decision_url'),
    'summary',json_extract(c.body,'$.result.summary'),'evidence_url',json_extract(c.body,'$.result.evidence_url'),
    'price_kopecks',json_extract(c.body,'$.price_kopecks'),'delivery_date',json_extract(c.body,'$.delivery_date')";

fn folded(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

fn group(
    db: &Connection,
    sql: &str,
    q: &WorkspaceSearch,
    words: &[String],
    unique: bool,
) -> Result<Value> {
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query(params![q.profile])?;
    let mut skip = q.offset;
    let mut items = Vec::new();
    let mut next = None;
    let mut seen = HashSet::new();
    while let Some(row) = rows.next()? {
        let mut item: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        if item["plan"].is_object() {
            super::workflow::decorate(db, &mut item)?;
        }
        let managed = item.as_object_mut().and_then(|m| m.remove("managed")) == Some(json!(1));
        if q.on_purchases_board && managed {
            continue;
        }
        if q.on_purchases_board
            && unique
            && !item["stage"]
                .as_str()
                .is_some_and(common::on_purchases_board)
        {
            continue;
        }
        let stage = match item["stage"].as_str() {
            Some("inbox") => "входящие",
            Some("review") => "оценка",
            Some("planned") => "запланирована",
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
        let parent = item
            .as_object_mut()
            .and_then(|fields| fields.remove("parent_terms"))
            .unwrap_or_default();
        if !words.is_empty() {
            let mut text = format!("{stage} {kind} {}", parent.as_str().unwrap_or_default());
            for value in item.as_object().unwrap().values().filter_map(Value::as_str) {
                text.push(' ');
                text.push_str(value);
            }
            for key in ["product", "plan"] {
                if let Some(product) = item[key].as_object() {
                    for field in ["supplier", "unit", "quantity", "tender"] {
                        if let Some(s) = product.get(field).and_then(Value::as_str) {
                            text.push(' ');
                            text.push_str(s);
                        }
                    }
                    if let Some(params) = product.get("parameters").and_then(Value::as_array) {
                        for param in params {
                            for field in ["name", "value"] {
                                text.push(' ');
                                text.push_str(param[field].as_str().unwrap_or_default());
                            }
                        }
                    }
                }
            }
            let text = folded(&text);
            if !words.iter().all(|word| text.contains(word)) {
                continue;
            }
        }
        if unique
            && let Some(source) = item["source_key"].as_str()
            && !seen.insert(source.to_owned())
        {
            continue;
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
    let words: Vec<_> = q
        .query
        .split_whitespace()
        .map(|s| folded(s.trim_start_matches('№')))
        .collect();
    // Public attachments are read-only. Keep them out of the contract picker and
    // the default cross-workspace search. Only current versions are listed.
    if q.kind == RegistryDocuments {
        let sql = "
            SELECT json_object(
              'id',j.purchase,'number',json_extract(s.body,'$.number'),
              'tender_title',json_extract(s.body,'$.title'),
              'card',CASE WHEN p.task IS NOT NULL THEN '#'||p.task END,
              'name',j.filename,'title',json_extract(d.value,'$.title'),
              'url',json_extract(d.value,'$.url'),'local_id',f.job,
              'size_bytes',length(f.content))
            FROM registry_jobs j
            JOIN snapshots s ON s.seq=(
              SELECT seq FROM snapshots WHERE purchase=j.purchase AND kind='detail'
              ORDER BY seq DESC LIMIT 1)
            JOIN json_each(s.body,'$.files') d ON json_extract(d.value,'$.id')=j.remote_id
              AND coalesce(json_extract(d.value,'$.version'),'')=j.version
            LEFT JOIN registry_files f ON f.job=j.seq
            LEFT JOIN purchase_primary p ON p.source_key='estore:'||j.purchase
            WHERE j.kind='file' AND j.active=1 AND (?1 IS NULL OR EXISTS(
              SELECT 1 FROM purchase_identities WHERE profile=?1 AND source_key='estore:'||j.purchase))
            ORDER BY p.task IS NULL,j.seq DESC";
        return Ok(json!({"registry_documents":group(db,sql,q,&words,false)?}));
    }
    let purchases = format!(
        "SELECT json_object({FIELDS},'managed',EXISTS(SELECT 1 FROM tender_states t WHERE t.source_key=i.source_key AND t.state!='research'),'parent_terms',(SELECT group_concat(r.purchase||' '||coalesce(json_extract(r.body,'$.number'),'')||' '||json_extract(d.body,'$.title')||' '||coalesce(json_extract(r.body,'$.customer'),'')) FROM research r JOIN cards d USING(profile,purchase)
          WHERE r.profile=c.profile AND (r.purchase=c.purchase OR r.purchase IN (SELECT l.purchase FROM research_links l WHERE l.profile=c.profile AND l.related=c.purchase)) AND r.revision=(SELECT max(revision) FROM research n WHERE n.profile=r.profile AND n.purchase=r.purchase) AND d.revision=(SELECT max(revision) FROM cards n WHERE n.profile=d.profile AND n.purchase=d.purchase)),
          'linked_tasks',json((SELECT json_group_array(k.task)
          FROM purchase_identities sibling JOIN kanzo_links k ON k.profile=sibling.profile AND k.purchase=sibling.purchase
          WHERE sibling.source_key=i.source_key)))
        {CURRENT} {LATEST} AND i.source_key NOT IN (SELECT source_key FROM closed_sources)
        ORDER BY c.recorded_at DESC,c.profile,c.purchase"
    );
    // A contract may already have a result or be in progress before the first attachment.
    let contracts = format!(
        "SELECT body FROM (
        SELECT json_object({FIELDS},'document',d.document,'kind',d.kind,
        'filename',d.filename,'size_bytes',d.size_bytes,'revision',d.revision,
        'date',coalesce(d.recorded_at,c.recorded_at)) AS body,
        coalesce(d.recorded_at,c.recorded_at) AS stamp,d.document AS position
        {CURRENT} LEFT JOIN contract_documents d ON d.profile=c.profile AND d.purchase=c.purchase
        {LATEST} AND (d.document IS NOT NULL OR c.stage IN ('won','executing','completed')
            OR json_extract(c.body,'$.result.summary') IS NOT NULL)
        UNION ALL
        SELECT json_object('document',document,'kind',kind,'filename',filename,'size_bytes',size_bytes,
                           'revision',revision,'date',recorded_at),recorded_at,document
        FROM contract_documents WHERE profile IS NULL AND ?1 IS NULL
        ) ORDER BY stamp DESC,position DESC"
    );
    let mut out = json!({});
    for (kind, key, sql) in [
        (Purchases, "purchases", purchases.as_str()),
        (Contracts, "contracts", contracts.as_str()),
        (Prices, "prices", PRICES),
    ] {
        if q.kind == All || q.kind == kind {
            out[key] = group(
                db,
                sql,
                q,
                &words,
                kind == Purchases && (q.unique_purchases || q.on_purchases_board),
            )?;
        }
    }
    Ok(out)
}
