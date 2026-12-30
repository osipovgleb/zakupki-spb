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
            let target = v["target"]
                .as_i64()
                .ok_or_else(|| bad("Нужна целевая рентабельность"))?;
            ensure!(
                (minutes == 0 || (5..=1440).contains(&minutes)) && (0..=1000).contains(&target),
                bad("Интервал от 5 до 1440 минут или 0. Цель от 0 до 1000%.")
            );
            let rules = v["rules"].as_array().ok_or_else(|| bad("Нужны правила"))?;
            ensure!(
                rules.len() <= 30
                    && rules
                        .iter()
                        .all(|r| r["project"].as_str().is_some_and(valid_key)
                            && r["term"].as_str().is_some_and(|s| required(s, 120))),
                bad("Укажите проект и фразу для каждого правила")
            );
            let changed=db.execute("UPDATE feed SET minutes=?1,target=?2,rules=?3,revision=revision+1 WHERE revision=?4",
                params![minutes,target,v["rules"].to_string(),v["revision"].as_i64()])?;
            ensure!(changed == 1, Fault::Conflict);
        }
        "feed_status" | "feed_read" => {}
        _ => return Err(Fault::Missing.into()),
    }
    let mut status: Value = serde_json::from_str(&db.query_row(
        "SELECT json_object(
        'minutes',minutes,'target',target,'rules',json(rules),'revision',revision,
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
    }
    Ok(status)
}

// Divide only once, rounding the spending limit down to the nearest kopeck.
fn forecast(e: &Estimate, target: u32) -> Result<Value> {
    ensure!(
        e.total > 0
            && e.priced <= e.total
            && e.bid_kopecks > 0
            && e.bid_kopecks <= 9_000_000_000_000_000
            && e.cost_kopecks <= 9_000_000_000_000_000
            && (e.priced == 0 || e.cost_kopecks > 0),
        bad("Проверьте количество позиций, цену оферты и затраты")
    );
    let remaining = (e.bid_kopecks * 100 / (100 + target as u64)) as i64 - e.cost_kopecks as i64;
    let mut result = json!({"target":target,"remaining_kopecks":remaining});
    if e.total == e.priced && e.overhead_included {
        let profit = e.bid_kopecks as i64 - e.cost_kopecks as i64;
        result["profit_kopecks"] = json!(profit);
        result["roi"] = json!(profit as f64 * 100.0 / e.cost_kopecks as f64);
    }
    Ok(result)
}
const LATEST:&str="SELECT r.body,r.recorded_at,
    json_extract(c.body,'$.title'),json_extract(c.body,'$.url'),json_extract(p.body,'$.name'),
    (SELECT json_group_array(json_object('project',l.project,'task',l.task)) FROM kanzo_links l
     WHERE l.profile=r.profile AND l.purchase=r.purchase)
    FROM research r JOIN profiles p USING(profile)
    JOIN cards c ON c.profile=r.profile AND c.purchase=r.purchase AND c.revision=(
       SELECT max(n.revision) FROM cards n WHERE n.profile=r.profile AND n.purchase=r.purchase)
    WHERE r.revision=(SELECT max(t.revision) FROM research t WHERE t.profile=r.profile AND t.purchase=r.purchase)
    AND (?1 IS NULL OR r.profile=?1) AND (?2 IS NULL OR r.purchase=?2)
    ORDER BY r.recorded_at DESC,r.profile,r.purchase";

fn latest(db: &Connection, profile: Option<&str>, id: Option<&str>) -> Result<Vec<Value>> {
    let target = db.query_row("SELECT target FROM feed", [], |r| r.get::<_, u32>(0))?;
    let mut stmt = db.prepare(LATEST)?;
    let mut rows = stmt.query(params![profile, id])?;
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        let mut item: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        for (i, name) in ["recorded_at", "title", "url", "supplier"]
            .iter()
            .enumerate()
        {
            item[*name] = json!(row.get::<_, String>(i + 1)?);
        }
        item["links"] = serde_json::from_str(row.get_ref(5)?.as_str()?)?;
        if !item["estimate"].is_null() {
            item["forecast"] =
                forecast(&serde_json::from_value(item["estimate"].clone())?, target)?;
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
    if op == "research_get" {
        let mut item = old.ok_or(Fault::Missing)?;
        let mut query=tx.prepare("SELECT body,recorded_at FROM research WHERE profile=?1 AND purchase=?2 ORDER BY revision DESC")?;
        let mut history = vec![];
        let mut rows = query.query(params![profile, id])?;
        while let Some(row) = rows.next()? {
            let mut entry: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
            entry["recorded_at"] = json!(row.get::<_, String>(1)?);
            history.push(entry);
        }
        item["history"] = json!(history);
        return Ok(item);
    }
    let data = if op == "research_reply" {
        let old = old.ok_or(Fault::Missing)?;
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
        if old["phase"] == "ready" {
            data["phase"] = json!("checking");
        }
        if old["phase"] == "queued" {
            data["phase"] = json!("specs");
        }
        data["note"] = json!(text);
        data["comment"] = json!({"task":task,"id":comment});
        data["used_notes"] = json!([]);
        data["next_action"] = json!("Учесть комментарий и обновить вывод");
        tx.execute("UPDATE work_state SET state='auto', revision=revision+1 WHERE item=?1 AND state!='pass'",[format!("purchase:{profile}:{id}")])?;
        data
    } else if op == "research_enqueue" {
        if let Some(item) = old {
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
        let change: ResearchUpdate = serde_json::from_value(v.clone()).map_err(bad)?;
        ensure!(
            change.used_notes.len() <= 30,
            bad("Слишком много ссылок на заметки")
        );
        for note in &change.used_notes {
            ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM notes WHERE note=?1 AND private=0 AND (profile IS NULL OR (profile=?2 AND purchase=?3)))",params![note,profile,id],|r|r.get::<_,bool>(0))?,bad("Заметка недоступна этому исследованию"));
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
            forecast(&estimate, 0)?["profit_kopecks"].is_number()
        };
        ensure!(
            change.phase != Phase::Ready || complete,
            bad(
                "Для решения проверьте все позиции и накладные расходы. Сохраните промежуточный шаг и продолжайте поиск."
            )
        );
        json!({"profile":profile,"id":id,"phase":change.phase,"revision":change.revision+1,
            "used_notes":change.used_notes,
            "note":change.note,"risks":change.risks.as_deref().unwrap_or(old["risks"].as_str().unwrap_or("")),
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
    latest(db, Some(profile), Some(id))?
        .pop()
        .ok_or(Fault::Missing.into())
}
