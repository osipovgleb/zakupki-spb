use super::*;

pub(crate) fn product_cost(
    quantity: Option<&str>,
    unit_price: Option<u64>,
    parameters: Option<&[ItemParameter]>,
    supplier: Option<&str>,
) -> Result<Option<u64>> {
    ensure!(
        parameters.is_none_or(|rows| rows.len() <= 64
            && rows
                .iter()
                .all(|row| required(&row.name, 80) && required(&row.value, 500))),
        bad("У каждого параметра должны быть название и значение. Допустимо до 64 параметров.")
    );
    ensure!(
        supplier.is_none_or(|s| s.chars().count() <= 300),
        bad("Слишком длинное название поставщика")
    );
    let invalid =
        || bad("Укажите положительное количество с точностью до 6 знаков и цену в копейках");
    ensure!(
        unit_price.is_none_or(|n| n > 0 && n <= 9_000_000_000_000_000),
        invalid()
    );
    let Some(q) = quantity else {
        return Ok(None);
    };
    let raw = q.trim().replace(',', ".");
    let (a, b) = raw.split_once('.').unwrap_or((&raw, "0"));
    ensure!(
        !a.is_empty()
            && !b.is_empty()
            && b.len() <= 6
            && a.len() <= 12
            && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()),
        invalid()
    );
    let units = format!("{a}{b}").parse::<u128>().map_err(|_| invalid())?;
    ensure!(units > 0, invalid());
    let Some(price) = unit_price else {
        return Ok(None);
    };
    let scale = 10u128.pow(b.len() as u32);
    let total = (units * price as u128 + scale / 2) / scale;
    ensure!(total > 0 && total <= 9_000_000_000_000_000, invalid());
    Ok(Some(total as u64))
}

fn lines(db: &Connection, p: &str, id: &str) -> Result<Vec<Value>> {
    read_many(db,"SELECT c.body FROM research_links l JOIN cards c ON c.profile=l.profile AND c.purchase=l.related
        WHERE l.profile=?1 AND l.purchase=?2 AND c.revision=(SELECT max(revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase)
        AND json_extract(c.body,'$.plan') IS NOT NULL AND json_extract(c.body,'$.plan.status')!='removed'",params![p,id])
}
fn totals(rows: &[Value]) -> Result<(u64, u64, u64)> {
    let mut priced = 0;
    let mut total = 0u64;
    for n in rows.iter().filter_map(|x| x["price_kopecks"].as_u64()) {
        priced += 1;
        total = total
            .checked_add(n)
            .filter(|v| *v <= 9_000_000_000_000_000)
            .ok_or_else(|| bad("Слишком велика стоимость плана"))?;
    }
    Ok((rows.len() as u64, priced, total))
}
// Return the number of plan lines validated against this estimate.
pub fn validate_estimate(
    db: &Connection,
    p: &str,
    id: &str,
    e: &Value,
    ready: bool,
) -> Result<u64> {
    let (count, priced, total) = totals(&lines(db, p, id)?)?;
    if count > 0 && (!e.is_null() || ready) {
        ensure!(
            e["total"] == count
                && e["priced"] == priced
                && e["cost_kopecks"].as_u64().is_some_and(|n| n >= total)
                && (!ready || priced == count),
            bad(format!(
                "Сверьте смету с планом: оценено {priced} из {count}, сумма позиций {total} коп. Добавьте накладные расходы один раз."
            ))
        );
    }
    Ok(count)
}

fn write(db: &Connection, p: &str, id: &str, mut card: Value) -> Result<Value> {
    let revision = card["revision"]
        .as_u64()
        .filter(|v| *v < u32::MAX as u64)
        .ok_or(Fault::Conflict)?
        + 1;
    card["revision"] = json!(revision);
    db.execute(
        "INSERT INTO cards(profile,purchase,revision,stage,body) VALUES(?1,?2,?3,'planned',?4)",
        params![p, id, revision as u32, card.to_string()],
    )?;
    super::super::purchases::record(db, p, id, "")?;
    Ok(card)
}

pub(super) fn save(
    db: &Connection,
    p: &str,
    id: &str,
    r: &mut Value,
    item: TenderItem,
) -> Result<Value> {
    ensure!(
        workflow(r) == "research" || matches!(workflow(r), "won" | "executing"),
        bad("Верните тендер на проверку перед изменением одобренного плана")
    );
    ensure!(
        valid_key(&item.line)
            && required(&item.title, 500)
            && required(&item.unit, 40)
            && item.spec_url.as_deref().is_none_or(valid_url)
            && item.url.as_deref().is_none_or(valid_url)
            && item.delivery_date.as_ref().is_none_or(
                |s| s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
            )
            && [&item.details, &item.alternatives]
                .iter()
                .all(|s| s.as_ref().is_none_or(|v| v.chars().count() <= 4000)),
        bad("Проверьте ключ позиции, название, единицу, дату и ссылку")
    );
    let price = product_cost(
        item.quantity.as_deref(),
        item.unit_kopecks,
        item.parameters.as_deref(),
        item.supplier.as_deref(),
    )?;
    let rows = lines(db, p, id)?;
    let old = rows.iter().find(|c| c["plan"]["line"] == item.line);
    let child = if let Some(c) = old {
        ensure!(
            c["revision"] == item.revision && c["plan"]["status"] == "planned",
            Fault::Conflict
        );
        c["id"].as_str().ok_or(Fault::Missing)?.to_owned()
    } else {
        ensure!(item.revision == 0, Fault::Conflict);
        db.query_row("SELECT 'manual-'||lower(hex(randomblob(16)))", [], |row| {
            row.get::<_, String>(0)
        })?
    };
    if old.is_some() {
        active(db, p, &child)?;
    }
    // Older agents submit neither structured requirements nor their source.
    // A form edit always includes parameters (even []), so it can clear both.
    let spec_url = item.spec_url.as_deref().or_else(|| {
        if item.parameters.is_some() {
            return None;
        }
        old.and_then(|c| c["plan"]["spec_url"].as_str())
    });
    let parameters = item
        .parameters
        .as_ref()
        .map(|rows| json!(rows))
        .or_else(|| {
            old.and_then(|c| c["plan"]["parameters"].as_array())
                .map(|rows| json!(rows))
        })
        .unwrap_or_else(|| json!([]));
    let card = json!({"profile":p,"id":child,"title":item.title,"revision":item.revision,
      "url":item.url.as_deref().unwrap_or_default(),"price_kopecks":price,"delivery_date":item.delivery_date,
      "stage":"planned","decision":item.details.as_deref().unwrap_or_default(),"decision_url":null,"result":null,
      "plan":{"tender":id,"line":item.line,"quantity":item.quantity,"unit":item.unit,"unit_kopecks":item.unit_kopecks,
         "supplier":item.supplier,"parameters":parameters,"spec_url":spec_url,"alternatives":item.alternatives,"status":"planned"}});
    let saved = write(db, p, &child, card)?;
    db.execute(
        "INSERT OR IGNORE INTO research_links(profile,purchase,related) VALUES(?1,?2,?3)",
        params![p, id, child],
    )?;
    if workflow(r) == "research" {
        recalculate(db, p, id, r, &rows, old.is_none())?;
    }
    append(
        db,
        r,
        &format!(
            "План закупок · {} · {} {}",
            item.title,
            item.quantity.as_deref().unwrap_or("уточнить"),
            item.unit
        ),
    )?;
    Ok(saved)
}
fn recalculate(
    db: &Connection,
    p: &str,
    id: &str,
    r: &mut Value,
    previous: &[Value],
    structure_changed: bool,
) -> Result<()> {
    let (count, priced, total) = totals(&lines(db, p, id)?)?;
    let (_, _, prior) = totals(previous)?;
    if r["phase"] == "not_recommended" {
        r["phase"] = json!("pricing");
        r["next_action"] = json!("Перепроверить расчёт и рекомендацию по изменённому плану");
    }
    let e = &mut r["estimate"];
    if e.is_null() {
        return Ok(());
    }
    if count == 0 || previous.is_empty() {
        // No previous item breakdown: the old estimate cannot be split safely.
        *e = Value::Null;
    } else {
        let extra = e["cost_kopecks"]
            .as_u64()
            .unwrap_or_default()
            .saturating_sub(prior);
        ensure!(
            total + extra <= 9_000_000_000_000_000,
            bad("Слишком велика сумма расходов")
        );
        e["total"] = json!(count);
        e["priced"] = json!(priced);
        e["cost_kopecks"] = json!(total + extra);
        if structure_changed {
            e["overhead_included"] = json!(false);
        }
    }
    if structure_changed || count != priced {
        r["phase"] = json!("pricing");
        r["next_action"] = json!("Проверить цены и накладные расходы по изменённому плану");
    }
    Ok(())
}

pub(super) fn order(db: &Connection, p: &str, id: &str, r: &Value, v: &Value) -> Result<Value> {
    let child = v["related"].as_str().ok_or(Fault::Missing)?;
    if v["restore"] == true {
        db.execute("DELETE FROM archived_tasks WHERE project='zakupki' AND task IN (SELECT task FROM purchase_primary WHERE source_key=?1)",[source(db,p,child)?])?;
    }
    active(db, p, child)?;
    let mut c = current(db, p, child)?;
    ensure!(
        c["plan"]["tender"] == id && c["revision"] == v["revision"],
        Fault::Conflict
    );
    let status = v["status"].as_str().unwrap_or_default();
    if status == "removed" && workflow(r) == "research" {
        let rows = lines(db, p, id)?;
        ensure!(c["plan"]["status"] == "planned", Fault::Conflict);
        db.execute(
            "DELETE FROM research_links WHERE profile=?1 AND purchase=?2 AND related=?3",
            params![p, id, child],
        )?;
        let mut updated = r.clone();
        recalculate(db, p, id, &mut updated, &rows, true)?;
        append(
            db,
            &mut updated,
            &format!(
                "Из плана убрана позиция «{}»",
                c["title"].as_str().unwrap_or_default()
            ),
        )?;
    } else {
        if status != "planned" {
            ensure!(
                matches!(workflow(r), "won" | "executing"),
                bad("Заказ материалов доступен только после победы")
            );
        }
        ensure!(
            matches!(status, "planned" | "to_buy" | "ordered" | "received")
                && c["plan"]["status"] != "removed",
            bad("Проверьте состояние заказа")
        );
        db.execute(
            "INSERT INTO tender_events(profile,purchase,revision,kind,detail) VALUES(?1,?2,?3,?4,?5)",
            params![p,id,r["revision"].as_i64(),format!("order_{status}"),c["title"].as_str()],
        )?;
        if status == "planned" && matches!(workflow(r), "won" | "executing") {
            c["plan"]["deferred"] = json!(true);
        } else {
            c["plan"]["deferred"] = json!(false);
        }
    }
    c["plan"]["status"] = json!(if status == "to_buy" {
        "planned"
    } else {
        status
    });
    write(db, p, child, c)
}

pub fn decorate(db: &Connection, c: &mut Value) -> Result<()> {
    if c["plan"]["status"] != "planned" {
        return Ok(());
    }
    let p = c["profile"].as_str().ok_or(Fault::Missing)?;
    let id = c["plan"]["tender"].as_str().ok_or(Fault::Missing)?;
    let state:String=db.query_row("SELECT CASE WHEN source_key IN (SELECT source_key FROM closed_tenders) THEN 'cancelled' WHEN state IN ('won','executing') THEN 'to_buy' WHEN state IN ('approved','submitted') THEN 'waiting' ELSE 'planned' END FROM tender_states WHERE profile=?1 AND purchase=?2",params![p,id],|row|row.get(0))?;
    if state != "to_buy" || c["plan"]["deferred"] != true {
        c["plan"]["status"] = json!(state);
    }
    Ok(())
}
