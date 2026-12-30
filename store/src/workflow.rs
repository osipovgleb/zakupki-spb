//! Owner decisions, agent work and journal changes share a single transaction.
use super::{Fault, bad, required, sqlite::read_many, valid_key, valid_url};
use anyhow::{Result, ensure};
use common::workflow::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

mod archive;
pub use archive::archive;
mod items;
mod tasks;
pub(crate) use items::product_cost;
pub use items::{decorate, validate_estimate};

pub fn active(db: &Connection, profile: &str, id: &str) -> Result<()> {
    ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM purchase_identities WHERE profile=?1 AND purchase=?2 AND source_key IN (SELECT source_key FROM closed_sources))",params![profile,id],|r|r.get::<_,bool>(0))?,bad("Сначала верните тендер из архива"));
    Ok(())
}
fn current(db: &Connection, p: &str, id: &str) -> Result<Value> {
    read_many(
        db,
        "SELECT body FROM cards WHERE profile=?1 AND purchase=?2 ORDER BY revision DESC LIMIT 1",
        params![p, id],
    )?
    .pop()
    .ok_or(Fault::Missing.into())
}
pub fn check_edit(db: &Connection, c: &common::Card) -> Result<()> {
    if c.revision == 0 {
        return Ok(());
    }
    active(db, &c.profile, &c.id)?;
    let old = current(db, &c.profile, &c.id)?;
    ensure!(
        old["plan"].is_null(),
        bad("Измените позицию в плане тендера")
    );
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tender_states WHERE profile=?1 AND purchase=?2)",
        params![c.profile, c.id],
        |r| r.get::<_, bool>(0),
    )? {
        ensure!(
            old["stage"] == json!(c.stage),
            bad("Меняйте статус тендера через решение в исследовании")
        );
    }
    Ok(())
}
pub fn check_link(db: &Connection, p: &str, id: &str) -> Result<()> {
    active(db, p, id)?;
    ensure!(
        current(db, p, id)?["plan"].is_null(),
        bad("У позиции плана один тендер. Измените её в этом тендере.")
    );
    Ok(())
}
fn journal(db: &Connection, p: &str, id: &str) -> Result<Value> {
    read_many(
        db,
        "SELECT body FROM research WHERE profile=?1 AND purchase=?2 ORDER BY revision DESC LIMIT 1",
        params![p, id],
    )?
    .pop()
    .ok_or(Fault::Missing.into())
}
fn append(db: &Connection, r: &mut Value, note: &str) -> Result<()> {
    let revision = r["revision"]
        .as_u64()
        .filter(|v| *v < u32::MAX as u64)
        .ok_or(Fault::Conflict)?
        + 1;
    r["revision"] = json!(revision);
    r["note"] = json!(note);
    r["delegate_to"] = Value::Null;
    r["comment"] = Value::Null;
    r["used_notes"] = json!([]);
    db.execute(
        "INSERT INTO research(profile,purchase,revision,body) VALUES(?1,?2,?3,?4)",
        params![
            r["profile"].as_str(),
            r["id"].as_str(),
            revision as u32,
            r.to_string()
        ],
    )?;
    Ok(())
}
pub fn legacy_state(r: &mut Value, stage: &str) {
    if r["workflow"].is_null() {
        match stage {
            "skipped" => r["workflow"] = json!("rejected"),
            "lost" => r["workflow"] = json!("lost"),
            "completed" => r["workflow"] = json!("completed"),
            _ => {}
        }
    }
}
fn workflow(r: &Value) -> &str {
    r["workflow"].as_str().unwrap_or("research")
}
fn closed(state: &str) -> bool {
    matches!(
        state,
        "unviable" | "archived" | "rejected" | "lost" | "cancelled" | "expired"
    )
}
fn source(db: &Connection, p: &str, id: &str) -> Result<String> {
    Ok(db.query_row(
        "SELECT source_key FROM purchase_identities WHERE profile=?1 AND purchase=?2",
        params![p, id],
        |r| r.get(0),
    )?)
}
pub fn detail(db: &Connection, p: &str, id: &str, item: &mut Value) -> Result<()> {
    item["specialists"] = json!(tasks::specialists(db, p, id)?);
    item["events"]=json!(read_many(db,"SELECT json_object('seq',seq,'kind',kind,'revision',revision,'detail',detail,'note',note),recorded_at
        FROM tender_events WHERE profile=?1 AND purchase=?2 ORDER BY seq DESC",params![p,id])?);
    item["personal_tasks"]=json!(read_many(db,"SELECT json_object('note',n.note,'text',n.text,'revision',n.revision,'state',
        CASE WHEN n.state!='done' AND n.note IN (SELECT note FROM cancelled_notes) THEN 'cancelled' ELSE n.state END,'archived',n.note IN (SELECT note FROM cancelled_notes),'original_state',n.state,
        'reminder',n.reminder,'priority',t.priority,'blocking',t.blocking,'key',t.task_key,'reason',ctx.reason,'actor',json(ctx.actor))
        FROM note_purchase_scope s JOIN notes n USING(note) LEFT JOIN personal_tasks t USING(note) LEFT JOIN task_context ctx USING(note)
        WHERE s.profile=?1 AND s.purchase=?2 ORDER BY n.note DESC",params![p,id])?);
    item["placements"]=json!(read_many(db,"SELECT json_object('project',l.project,'task',l.task,'archived',
      l.source_key IN (SELECT source_key FROM closed_tenders) OR EXISTS(SELECT 1 FROM archived_tasks a WHERE a.task=l.task AND a.project=l.project))
      FROM purchase_locations l JOIN purchase_identities i USING(source_key) WHERE i.profile=?1 AND i.purchase=?2 AND l.project!='zakupki'",params![p,id])?);
    if let Some(rows) = item["related_purchases"].as_array_mut() {
        for c in rows {
            items::decorate(db, c)?;
            c["archived"]=json!(db.query_row("SELECT source_key IN (SELECT source_key FROM closed_sources) FROM purchase_identities WHERE profile=?1 AND purchase=?2",params![p,c["id"].as_str()],|r|r.get::<_,bool>(0))?);
        }
    }
    Ok(())
}

fn decide(db: &Connection, p: &str, id: &str, r: &mut Value, v: &Value) -> Result<()> {
    let action = v["action"].as_str().unwrap_or_default();
    if action == "move" {
        let column = v["column"].as_str().ok_or(Fault::Missing)?;
        if column == "approved" && workflow(r) == "approved" {
            db.execute(
                "DELETE FROM research_columns WHERE profile=?1 AND purchase=?2",
                params![p, id],
            )?;
            return Ok(());
        }
        ensure!(
            matches!(column, "todo" | "doing" | "review" | "transferred" | "done"),
            bad("Выберите рабочую колонку")
        );
        let key = source(db, p, id)?;
        if db.query_row(
            "SELECT ?1 IN (SELECT source_key FROM closed_tenders)",
            [&key],
            |row| row.get::<_, bool>(0),
        )? {
            decide(db, p, id, r, &json!({"action":"restore"}))?;
        }
        if column == "todo" && workflow(r) == "research" {
            db.execute("DELETE FROM research_transfers WHERE source_key=?1", [key])?;
        }
        db.execute("INSERT INTO research_columns VALUES(?1,?2,?3,?4)
           ON CONFLICT(profile,purchase) DO UPDATE SET revision=excluded.revision,column_id=excluded.column_id",
           params![p,id,r["revision"].as_i64(),column])?;
        return Ok(());
    }
    let mut card = current(db, p, id)?;
    legacy_state(r, card["stage"].as_str().unwrap_or_default());
    let old = workflow(r).to_owned();
    let reason = v["reason"].as_str().unwrap_or_default().trim();
    let key = source(db, p, id)?;
    let archived = db.query_row(
        "SELECT ?1 IN (SELECT source_key FROM closed_tenders)",
        [&key],
        |r| r.get::<_, bool>(0),
    )?;
    ensure!(
        archived == (action == "restore"),
        bad("Проверьте текущее состояние тендера")
    );
    ensure!(reason.chars().count() <= 4000, bad("Сократите обоснование"));
    let (state, label, stage, next) = match action {
        "approved" if old == "research" => {
            let lines = validate_estimate(db, p, id, &r["estimate"], true)?;
            ensure!(
                r["phase"] == "ready"
                    || (r["phase"] == "not_recommended"
                        && lines > 0
                        && r["estimate"]["overhead_included"] == true),
                bad("Сначала завершите расчёт и передайте на одобрение")
            );
            ensure!(
                !tasks::waiting(db, p, id)?,
                bad("Сначала закройте задачи, требующие ответа")
            );
            (
                "approved",
                "Участие одобрено",
                "bid",
                "Подготовить пакет заявки",
            )
        }
        "submitted" if old == "approved" => (
            "submitted",
            "Заявка подана",
            "submitted",
            "Дождаться результата",
        ),
        "won" if old == "submitted" => (
            "won",
            "Победа подтверждена",
            "won",
            "Закупить позиции по плану",
        ),
        "executing" if old == "won" => (
            "executing",
            "Начато исполнение",
            "executing",
            "Проверить поставку и приёмку",
        ),
        "completed" if matches!(old.as_str(), "won" | "executing") => {
            ensure!(required(reason, 4000), bad("Укажите фактический результат"));
            card["result"]["summary"] = json!(reason);
            ("completed", "Исполнение завершено", "completed", "")
        }
        "lost" if old == "submitted" => ("lost", "Не выиграли", "lost", ""),
        "unviable" if old == "research" => {
            ensure!(
                required(reason, 4000),
                bad("Обоснуйте, почему участие нецелесообразно")
            );
            ("unviable", "Нецелесообразно", "skipped", "")
        }
        "rejected" if matches!(old.as_str(), "research" | "approved") => {
            ("rejected", "Отклонено владельцем", "skipped", "")
        }
        "expired" if matches!(old.as_str(), "research" | "approved") => {
            ("expired", "Срок подачи истёк", "skipped", "")
        }
        "cancelled" => ("cancelled", "Отменено заказчиком", "", ""),
        "archived" => ("archived", "В архиве", "", ""),
        "restore" => {
            let state =
                r["before_close"]
                    .as_str()
                    .unwrap_or(if closed(&old) { "research" } else { &old });
            let stage =
                r["before_stage"]
                    .as_str()
                    .unwrap_or(if closed(&old) { "review" } else { "" });
            (
                state,
                "Возвращено из архива",
                stage,
                "Проверить актуальность условий",
            )
        }
        "revisit" if old == "approved" => (
            "research",
            "Возвращено на проверку",
            "review",
            "Обновить расчёт",
        ),
        _ => return Err(bad("Этот переход сейчас недоступен").into()),
    };
    let state = state.to_owned();
    let stage = stage.to_owned();
    if closed(&state) {
        r["before_close"] = json!(old);
        r["before_stage"] = card["stage"].clone();
        if let Some(number) = key.strip_prefix("estore:") {
            db.execute("INSERT OR IGNORE INTO feed_exclusions(purchase,body) VALUES(?1,coalesce(
            (SELECT body FROM tender_cards WHERE profile=?2 AND purchase=?3),
            (SELECT f.value FROM feed,json_each(feed.payload,'$.rows') f WHERE json_extract(f.value,'$.id')=?1),
            json_object('id',?1,'title',?4,'detail_url',?5,'number',?1)))",params![number,p,id,card["title"].as_str(),card["url"].as_str()])?;
        }
    } else if action == "restore"
        && let Some(number) = key.strip_prefix("estore:")
    {
        db.execute("DELETE FROM feed_exclusions WHERE purchase=?1", [number])?;
    }
    if !stage.is_empty() && card["stage"] != stage {
        card["stage"] = json!(stage);
        super::sqlite::insert_card(db, serde_json::from_value(card)?)?;
    }
    db.execute(
        "DELETE FROM tender_followups WHERE profile=?1 AND purchase=?2",
        params![p, id],
    )?;
    if action == "approved" {
        r["phase"] = json!("ready");
        db.execute(
            "INSERT INTO tender_followups(profile,purchase,reason) VALUES(?1,?2,'package')",
            params![p, id],
        )?;
    }
    if action == "revisit" {
        db.execute("DELETE FROM research_transfers WHERE source_key=?1", [&key])?;
        r["package"] = Value::Null;
    }
    if action == "revisit" || (action == "restore" && r["phase"] == "not_recommended") {
        r["phase"] = json!("checking");
    }
    r["workflow"] = json!(state);
    r["reason"] = json!(reason);
    r["next_action"] = json!(next);
    append(
        db,
        r,
        &if reason.is_empty() {
            label.to_owned()
        } else {
            format!("{label} · {reason}")
        },
    )
}

pub fn command(db: &mut Connection, op: &str, mut v: Value) -> Result<Value> {
    if op == "tender_followups" {
        return tasks::followups(db, v);
    }
    let p = v
        .as_object_mut()
        .ok_or(Fault::Missing)?
        .remove("profile")
        .and_then(|x| x.as_str().map(str::to_owned))
        .ok_or(Fault::Missing)?;
    let p = p.as_str();
    let id = v["id"]
        .as_str()
        .filter(|s| valid_key(s))
        .ok_or(Fault::Missing)?
        .to_owned();
    let id = id.as_str();
    let tx = db.transaction()?;
    let mut r = journal(&tx, p, id)?;
    if op != "tender_decide" {
        active(&tx, p, id)?;
    }
    if matches!(op, "tender_decide" | "bid_package") {
        ensure!(r["revision"] == v["revision"], Fault::Conflict);
    }
    let result = match op {
        "tender_decide" => {
            decide(&tx, p, id, &mut r, &v)?;
            None
        }
        "tender_start_error" => {
            ensure!(
                r["revision"] == v["revision"] && r["phase"] == "queued",
                Fault::Conflict
            );
            let reason = v["error"]
                .as_str()
                .filter(|s| required(s, 1000))
                .ok_or(Fault::Missing)?;
            tx.execute("INSERT OR IGNORE INTO tender_followups(profile,purchase,reason) VALUES(?1,?2,'start')",params![p,id])?;
            tx.execute("UPDATE tender_followups SET error=?3 WHERE profile=?1 AND purchase=?2 AND reason='start' AND error IS NOT ?3",params![p,id,reason])?;
            Some(json!({"ok":true}))
        }
        "tender_item" => Some(items::save(
            &tx,
            p,
            id,
            &mut r,
            serde_json::from_value(v).map_err(bad)?,
        )?),
        "order_status" => Some(items::order(&tx, p, id, &r, &v)?),
        "personal_task" => Some(tasks::save(
            &tx,
            p,
            id,
            serde_json::from_value(v).map_err(bad)?,
        )?),
        "similar_chats" => Some(tasks::similar(
            &tx,
            p,
            id,
            serde_json::from_value(v).map_err(bad)?,
        )?),
        "knowledge_append" => Some(tasks::learn(&tx, serde_json::from_value(v).map_err(bad)?)?),
        "bid_package" => {
            let pack: BidPackage = serde_json::from_value(v).map_err(bad)?;
            ensure!(
                workflow(&r) == "approved"
                    && required(&pack.draft, 24000)
                    && pack.documents.len() <= 100,
                bad("Проверьте одобрение, текст заявки и файлы")
            );
            for document in &pack.documents {
                ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM contract_documents WHERE profile=?1 AND purchase=?2 AND document=?3)",params![p,id,document],|r|r.get::<_,bool>(0))?,bad("Документ другого тендера"));
            }
            r["package"] = json!(pack);
            r["next_action"] = json!("Проверить пакет, подписать и подать заявку");
            append(&tx, &mut r, "Подготовлен черновик заявки")?;
            None
        }
        _ => return Err(Fault::Missing.into()),
    };
    tx.commit()?;
    match result {
        Some(out) => Ok(out),
        None => super::radar::research(db, "research_get", json!({"profile":p,"id":id})),
    }
}
