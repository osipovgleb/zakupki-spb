//! SQLite adapter for the active registry snapshot and the independent research journal.
use super::{Fault, bad, required, valid_key};
use anyhow::{Result, ensure};
use common::research::{Estimate, Phase, ResearchUpdate};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn feed(db: &Connection, op: &str, v: Value) -> Result<Value> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    match op {
        "feed_exclude" => {
            let id = v["id"].as_str().ok_or_else(|| bad("Нет номера тендера"))?;
            let excluded = v["excluded"]
                .as_bool()
                .ok_or_else(|| bad("Укажите действие с архивом"))?;
            if excluded {
                let changed = db.execute(
                    "INSERT OR IGNORE INTO feed_exclusions(purchase,body)
                     SELECT ?1,f.value FROM feed,json_each(feed.payload,'$.rows') f
                     WHERE json_extract(f.value,'$.id')=?1",
                    [id],
                )?;
                ensure!(
                    changed == 1,
                    bad("Тендер уже исключён или покинул ленту. Обновите список.")
                );
            } else {
                db.execute("DELETE FROM feed_exclusions WHERE purchase=?1", [id])?;
            }
            return Ok(json!({"excluded":excluded}));
        }
        "feed_preview" => {
            // Speed up first use only. Never replace a complete result with one page.
            db.execute(
                "UPDATE feed SET payload=?1 WHERE refreshed=0",
                [v.to_string()],
            )?;
        }
        "feed_replace" => {
            ensure!(
                v["rows"].is_array() && v["total"].is_number(),
                bad("Нет списка закупок")
            );
            db.execute(
                "UPDATE feed SET payload=?1,refreshed=?2,attempted=?2,warning=NULL",
                params![v.to_string(), now],
            )?;
        }
        "feed_failure" => {
            db.execute(
                "UPDATE feed SET attempted=?1,warning=?2",
                params![now, v["message"].as_str().unwrap_or("Реестр недоступен")],
            )?;
        }
        "feed_configure" => {
            let minutes = v["minutes"].as_i64().ok_or_else(|| bad("Нужен интервал"))?;
            ensure!(
                minutes == 0 || (5..=1440).contains(&minutes),
                bad("Интервал от 5 до 1440 минут или 0.")
            );
            let changed = db.execute(
                "UPDATE feed SET minutes=?1,revision=revision+1 WHERE revision=?2",
                params![minutes, v["revision"].as_i64()],
            )?;
            ensure!(changed == 1, Fault::Conflict);
        }
        "feed_status" | "feed_read" => {}
        _ => return Err(Fault::Missing.into()),
    }
    let mut status: Value = serde_json::from_str(&db.query_row(
        "SELECT json_object(
        'minutes',minutes,'revision',revision,'excluded_count',(SELECT count(*) FROM archived_feed),
        'attempted',attempted,'refreshed',refreshed,'warning',warning,
        'due',minutes>0 AND (attempted=0 OR attempted+minutes*60<=?1)) FROM feed",
        [now],
        |r| r.get::<_, String>(0),
    )?)?;
    if op == "feed_read" {
        let payload: Option<String> = db.query_row("SELECT payload FROM feed", [], |r| r.get(0))?;
        status["data"] = match payload {
            Some(p) => serde_json::from_str(&p)?,
            None => Value::Null,
        };
        let archived = super::sqlite::read_many(
            db,
            "SELECT body FROM archived_feed ORDER BY position DESC",
            [],
        )?;
        if !archived.is_empty()
            && let Some(rows) = status["data"].get_mut("rows").and_then(Value::as_array_mut)
        {
            let ids: std::collections::HashSet<_> =
                archived.iter().filter_map(|v| v["id"].as_str()).collect();
            rows.retain(|v| !v["id"].as_str().is_some_and(|id| ids.contains(id)));
        }
        status["excluded"] = Value::Array(archived);
    }
    Ok(status)
}

fn forecast(e: &Estimate) -> Result<Option<Value>> {
    ensure!(
        e.total > 0
            && e.priced <= e.total
            && e.bid_kopecks > 0
            && e.bid_kopecks <= 9_000_000_000_000_000
            && e.cost_kopecks <= 9_000_000_000_000_000
            && (e.priced == 0 || e.cost_kopecks > 0),
        bad("Проверьте количество позиций, цену оферты и затраты")
    );
    if e.total != e.priced || !e.overhead_included {
        return Ok(None);
    }
    let profit = e.bid_kopecks as i64 - e.cost_kopecks as i64;
    Ok(Some(json!({
        "profit_kopecks": profit,
        "roi": profit as f64 * 100.0 / e.cost_kopecks as f64,
    })))
}
const LATEST:&str="SELECT r.body,r.recorded_at,
    json_extract(c.body,'$.title'),json_extract(c.body,'$.url'),
    (SELECT json_group_array(json_object('project',l.project,'task',l.task,'profile',l.profile,'id',l.purchase))
     FROM purchase_locations l WHERE l.source_key=i.source_key AND NOT EXISTS(SELECT 1 FROM archived_tasks a WHERE a.task=l.task AND a.project=l.project)), i.source_key,
    c.revision, length(trim(coalesce(json_extract(c.body,'$.decision'),'')))>0,
    (SELECT count(*) FROM research_links x WHERE x.profile=r.profile AND x.purchase=r.purchase),
    (SELECT t.project FROM research_transfers t WHERE t.source_key=i.source_key),
    i.source_key IN (SELECT source_key FROM closed_sources), c.stage,
    (SELECT column_id FROM research_columns m WHERE m.profile=r.profile AND m.purchase=r.purchase AND m.revision=r.revision),
    (SELECT change FROM card_changes x WHERE x.profile=c.profile AND x.purchase=c.purchase
        AND x.stage IS NOT x.previous_stage ORDER BY x.revision DESC LIMIT 1)
    FROM research r
    JOIN purchase_identities i ON i.profile=r.profile AND i.purchase=r.purchase
    JOIN cards c ON c.profile=r.profile AND c.purchase=r.purchase AND c.revision=(
       SELECT max(n.revision) FROM cards n WHERE n.profile=r.profile AND n.purchase=r.purchase)
    WHERE r.revision=(SELECT max(t.revision) FROM research t WHERE t.profile=r.profile AND t.purchase=r.purchase)
    AND (?1 IS NULL OR r.profile=?1) AND (?2 IS NULL OR r.purchase=?2)
    ORDER BY r.recorded_at DESC,r.profile,r.purchase";

fn latest(db: &Connection, profile: Option<&str>, id: Option<&str>) -> Result<Vec<Value>> {
    let mut stmt = db.prepare(LATEST)?;
    let mut rows = stmt.query(params![profile, id])?;
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        let mut item: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        for (i, name) in ["recorded_at", "title", "url"].iter().enumerate() {
            item[*name] = json!(row.get::<_, String>(i + 1)?);
        }
        item["links"] = serde_json::from_str(row.get_ref(4)?.as_str()?)?;
        item["source_key"] = json!(row.get::<_, String>(5)?);
        item["archived"] = json!(row.get::<_, bool>(10)?);
        item["column"] = json!(row.get::<_, Option<String>>(12)?);
        super::workflow::legacy_state(&mut item, &row.get::<_, String>(11)?);
        item["stage_change"] = serde_json::from_str(row.get_ref(13)?.as_str()?)?;
        if let Some(project) = row.get::<_, Option<String>>(9)? {
            item["destination"] = json!(project);
        }
        // The board compares the journal with the independently stored purchase.
        // Keep this summary out of journal revisions and the agent's write payload.
        let p = item["profile"].as_str().unwrap_or_default();
        let k = item["id"].as_str().unwrap_or_default();
        let (waiting,open,priced,problem,queued,event)=db.query_row("SELECT
            EXISTS(SELECT 1 FROM personal_tasks a JOIN notes n USING(note) WHERE a.profile=?1 AND a.purchase=?2 AND a.blocking=1 AND n.state!='done' AND n.note NOT IN (SELECT note FROM cancelled_notes)),
            (SELECT count(*) FROM note_purchase_scope a JOIN notes n USING(note) WHERE a.profile=?1 AND a.purchase=?2 AND n.state!='done' AND n.note NOT IN (SELECT note FROM cancelled_notes)),
            (SELECT count(*) FROM research_links a JOIN cards c ON c.profile=a.profile AND c.purchase=a.related WHERE a.profile=?1 AND a.purchase=?2 AND c.revision=(SELECT max(revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase) AND json_extract(c.body,'$.price_kopecks') IS NOT NULL),
            (SELECT error FROM tender_followups WHERE profile=?1 AND purchase=?2),
            (SELECT reason FROM tender_followups WHERE profile=?1 AND purchase=?2 AND error IS NULL),
            (SELECT max(seq) FROM tender_events WHERE profile=?1 AND purchase=?2)",params![p,k],|r|Ok((r.get::<_,bool>(0)?,r.get::<_,u32>(1)?,r.get::<_,u32>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<i64>>(5)?)))?;
        item["waiting"] = json!(waiting);
        item["open_tasks"] = json!(open);
        item["priced_count"] = json!(priced);
        item["followup_error"] = json!(problem);
        item["followup"] = json!(queued);
        item["last_event"] = json!(event);
        if id.is_none() {
            let stage: String = row.get(11)?;
            item["in_research"] = json!(
                super::purchases::research_stage(&stage)
                    && item["archived"] != true
                    && item["destination"].is_null()
            );
            item["purchase_stage"] = json!(stage);
            item["purchase_revision"] = json!(row.get::<_, i64>(6)?);
            item["has_decision"] = json!(row.get::<_, bool>(7)?);
            item["related_count"] = json!(row.get::<_, i64>(8)?);
            item["related_ids"]=serde_json::from_str(&db.query_row("SELECT json_group_array(related) FROM research_links WHERE profile=?1 AND purchase=?2",params![item["profile"].as_str(),item["id"].as_str()],|row|row.get::<_,String>(0))?)?;
        }
        if !item["estimate"].is_null() {
            item["forecast"] = json!(forecast(&serde_json::from_value(
                item["estimate"].clone()
            )?)?);
        }
        out.push(item);
    }
    Ok(out)
}
pub fn research(db: &mut Connection, op: &str, v: Value) -> Result<Value> {
    let profile = v["profile"].as_str();
    if op == "research_board" {
        return Ok(json!({"items":latest(db,profile,None)?}));
    }
    let profile = profile
        .filter(|s| valid_key(s))
        .ok_or_else(|| bad("Укажите поставщика"))?;
    let id = v["id"]
        .as_str()
        .filter(|s| valid_key(s))
        .ok_or_else(|| bad("Укажите закупку"))?;
    let tx = db.transaction()?;
    let old = latest(&tx, Some(profile), Some(id))?.pop();
    if op != "research_get" {
        super::workflow::active(&tx, profile, id)?;
        if op == "research_enqueue" {
            super::workflow::check_link(&tx, profile, id)?;
        }
    }
    if op == "research_get" {
        let mut item = old.ok_or(Fault::Missing)?;
        let mut query = tx.prepare(
            "SELECT r.body,r.recorded_at,a.actor FROM research r
            LEFT JOIN research_authors a USING(profile,purchase,revision)
            WHERE r.profile=?1 AND r.purchase=?2 ORDER BY r.revision DESC",
        )?;
        let mut history = vec![];
        let mut rows = query.query(params![profile, id])?;
        while let Some(row) = rows.next()? {
            let mut entry: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
            entry["recorded_at"] = json!(row.get::<_, String>(1)?);
            entry["actor"] = serde_json::from_str(
                row.get::<_, Option<String>>(2)?
                    .as_deref()
                    .unwrap_or("null"),
            )?;
            history.push(entry);
        }
        item["history"] = json!(history);
        item["tender"] = json!(super::tenders::get(&tx, profile, id)?);
        item["related_purchases"] = json!(super::sqlite::read_many(&tx,
            "SELECT c.body, c.recorded_at FROM research_links r JOIN cards c
             ON c.profile=r.profile AND c.purchase=r.related
             WHERE r.profile=?1 AND r.purchase=?2 AND c.revision=(
               SELECT max(n.revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase
             ) ORDER BY c.recorded_at DESC,c.purchase",
            params![profile,id])?);
        super::workflow::detail(&tx, profile, id, &mut item)?;
        return Ok(item);
    }
    if op == "research_link" {
        old.ok_or(Fault::Missing)?;
        let related = v["related"]
            .as_str()
            .filter(|s| valid_key(s) && *s != id)
            .ok_or_else(|| bad("Выберите другую закупку"))?;
        super::workflow::check_link(&tx, profile, related)?;
        match v["linked"].as_bool() {
            Some(true) => {
                let stage: String = tx.query_row(
                    "SELECT stage FROM cards WHERE profile=?1 AND purchase=?2 ORDER BY revision DESC LIMIT 1",
                    params![profile,related], |row| row.get(0),
                ).optional()?.ok_or(Fault::Missing)?;
                ensure!(
                    common::on_purchases_board(&stage),
                    bad("Выберите карточку с доски «Закупки»")
                );
                tx.execute(
                    "INSERT INTO research_links(profile,purchase,related) VALUES(?1,?2,?3)
                            ON CONFLICT DO NOTHING",
                    params![profile, id, related],
                )?;
            }
            Some(false) => {
                tx.execute(
                    "DELETE FROM research_links WHERE profile=?1 AND purchase=?2 AND related=?3",
                    params![profile, id, related],
                )?;
            }
            None => return Err(bad("Укажите действие для связи").into()),
        }
        tx.commit()?;
        return Ok(json!({"id":id,"related":related,"linked":v["linked"]}));
    }
    let data = if op == "research_reply" {
        let old = old.ok_or(Fault::Missing)?;
        ensure!(
            old["workflow"].as_str().is_none_or(|s| s == "research"),
            bad("Откройте чат одобренного тендера")
        );
        let task = v["task"]
            .as_i64()
            .filter(|t| *t > 0)
            .ok_or(Fault::Missing)?;
        let comment = v["comment"]
            .as_i64()
            .filter(|c| *c > 0)
            .ok_or_else(|| bad("Нет номера комментария"))?;
        let text = v["text"].as_str().unwrap_or("").trim();
        ensure!(required(text, 12000), bad("Проверьте текст комментария"));
        ensure!(
            old["links"]
                .as_array()
                .is_some_and(|links| links.iter().any(|l| l["task"] == task)),
            Fault::Missing
        );
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM research_replies WHERE task=?1 AND comment=?2)",
            params![task, comment],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(json!({"duplicate":true}));
        }
        // Read the latest revision in this transaction, even if the agent advanced while the user wrote.
        let mut data:Value=serde_json::from_str(&tx.query_row("SELECT body FROM research WHERE profile=?1 AND purchase=?2 ORDER BY revision DESC LIMIT 1", params![profile,id], |r| r.get::<_,String>(0))?)?;
        data["revision"] = json!(old["revision"].as_u64().unwrap_or(0) + 1);
        if old["phase"] == "ready" || old["phase"] == "not_recommended" {
            data["phase"] = json!("checking");
        }
        if old["phase"] == "queued" {
            data["phase"] = json!("specs");
        }
        data["note"] = json!(text);
        data["delegate_to"] = Value::Null;
        data["comment"] = json!({"task":task,"id":comment});
        data["used_notes"] = json!([]);
        data["next_action"] = json!("Учесть комментарий и обновить вывод");
        tx.execute("UPDATE work_state SET state='auto', revision=revision+1 WHERE item=?1 AND state!='pass'",[format!("purchase:{profile}:{id}")])?;
        data
    } else if op == "research_enqueue" {
        if let Some(mut item) = old {
            if let Some(project) = item.get("destination").and_then(Value::as_str) {
                tx.execute(
                    "DELETE FROM purchase_boards WHERE source_key=?1 AND project=?2",
                    params![item["source_key"].as_str(), project],
                )?;
                tx.commit()?;
                item = latest(db, Some(profile), Some(id))?
                    .pop()
                    .ok_or(Fault::Missing)?;
            }
            item["created"] = json!(false);
            return Ok(item);
        }
        let exists = tx
            .query_row(
                "SELECT 1 FROM cards WHERE profile=?1 AND purchase=?2 LIMIT 1",
                params![profile, id],
                |r| r.get::<_, u32>(0),
            )
            .optional()?;
        ensure!(exists.is_some(), Fault::Missing);
        json!({"profile":profile,"id":id,"phase":"queued","revision":1,"note":"В очереди на исследование",
            "next_action":"Проверить состав и требования закупки","risks":"","deadline":v["deadline"],"customer":v["customer"],"number":v["number"],"max_sum":v["max_sum"]})
    } else {
        let old = old.ok_or(Fault::Missing)?;
        ensure!(
            old["workflow"].as_str().is_none_or(|s| s == "research"),
            bad("Исследование уже завершено. Проверьте решение.")
        );
        let change: ResearchUpdate = serde_json::from_value(v.clone()).map_err(bad)?;
        let risks = change
            .risks
            .as_deref()
            .unwrap_or(old["risks"].as_str().unwrap_or(""));
        if change.phase == Phase::NotRecommended {
            ensure!(
                change.delegate_to.is_none() && !risks.trim().is_empty(),
                bad(
                    "Для рекомендации не участвовать укажите риск и условие пересмотра без передачи агенту"
                )
            );
        }
        if let Some(name) = &change.delegate_to {
            ensure!(change.phase != Phase::Ready && required(name,80)
                && tx.query_row("SELECT EXISTS(SELECT 1 FROM workspace_settings WHERE kind='agent' AND name=?1)",[name], |r| r.get::<_,bool>(0))?,
                bad("Для незавершённой проверки выберите агента из списка agents"));
        }
        ensure!(
            change.used_notes.len() <= 30,
            bad("Слишком много ссылок на заметки")
        );
        for note in &change.used_notes {
            ensure!(
                tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM notes WHERE note=?1)",
                    [note],
                    |r| r.get::<_, bool>(0)
                )?,
                bad("Заметка не найдена")
            );
        }
        ensure!(
            old["revision"] == change.revision && change.revision < u32::MAX,
            Fault::Conflict
        );
        ensure!(
            required(&change.note, 12000)
                && change
                    .risks
                    .as_deref()
                    .is_none_or(|s| s.chars().count() <= 4000),
            bad("Сохраните ход проверки и основные риски")
        );
        ensure!(
            change.phase == Phase::Ready
                || change
                    .next_action
                    .as_deref()
                    .is_some_and(|s| required(s, 1000)),
            bad("Нужен следующий шаг исследования")
        );
        let estimate = change
            .estimate
            .map(|e| json!(e))
            .unwrap_or_else(|| old["estimate"].clone());
        super::workflow::validate_estimate(
            &tx,
            profile,
            id,
            &estimate,
            change.phase == Phase::Ready,
        )?;
        let complete = if estimate.is_null() {
            false
        } else {
            let estimate: Estimate = serde_json::from_value(estimate.clone())?;
            if let Some(max) = old["max_sum"].as_str() {
                // Registry amounts have two fractional digits (registry::parse::money).
                let ceiling = max.replace('.', "").parse::<u64>()?;
                ensure!(
                    estimate.bid_kopecks <= ceiling,
                    bad("Цена оферты выше начальной цены лота")
                );
            }
            forecast(&estimate)?.is_some()
        };
        ensure!(
            change.phase != Phase::Ready || complete,
            bad(
                "Для решения проверьте все позиции и накладные расходы. Сохраните промежуточный шаг и продолжайте поиск."
            )
        );
        json!({"profile":profile,"id":id,"phase":change.phase,"revision":change.revision+1,
            "used_notes":change.used_notes,"delegate_to":change.delegate_to,
            "note":change.note,"risks":risks,
            "next_action":change.next_action,"estimate":estimate,"deadline":old["deadline"],"customer":old["customer"],"number":old["number"],"max_sum":old["max_sum"]})
    };
    tx.execute(
        "INSERT INTO research(profile,purchase,revision,body) VALUES(?1,?2,?3,?4)",
        params![profile, id, data["revision"].as_i64(), data.to_string()],
    )?;
    if op == "research_reply" {
        tx.execute("INSERT INTO research_replies(task,comment,profile,purchase,revision) VALUES(?1,?2,?3,?4,?5)", params![v["task"].as_i64(),v["comment"].as_i64(),profile,id,data["revision"].as_i64()])?;
    }
    tx.commit()?;
    let mut saved = latest(db, Some(profile), Some(id))?
        .pop()
        .ok_or(Fault::Missing)?;
    // Only the caller that inserted the journal may start a new investigation.
    if op == "research_enqueue" {
        saved["created"] = json!(true);
    }
    Ok(saved)
}
