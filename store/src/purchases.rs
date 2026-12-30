use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use url::Url;

use crate::sqlite::read_many;
use crate::{Fault, bad, valid_key};

// Journal entries outlive the decision, even if the last phase was pricing.
pub(super) fn research_stage(stage: &str) -> bool {
    matches!(stage, "inbox" | "review")
}

pub(super) fn source_key(link: &str, id: &str) -> String {
    if id.starts_with("manual-") {
        return format!("manual:{id}");
    }
    if let Ok(url) = Url::parse(link)
        && url.host_str() == Some("estore.gz-spb.ru")
        && let Some(procedure) = url
            .path()
            .strip_prefix("/electronicshop/procedure/form/view/")
    {
        let procedure = procedure.trim_end_matches('/');
        if !procedure.is_empty() && procedure.bytes().all(|b| b.is_ascii_digit()) {
            return format!("estore:{procedure}");
        }
    }
    // External sources can use query strings or fragments to distinguish notices.
    json!([link, id]).to_string()
}

pub fn record(db: &Connection, profile: &str, id: &str, url: &str) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO purchase_identities(profile,purchase,source_key) VALUES(?1,?2,?3)",
        params![profile, id, source_key(url, id)],
    )?;
    Ok(())
}

pub fn groups(db: &Connection, v: Value) -> Result<Value> {
    // The feed poll only needs active placements.
    if v["feed"] == true {
        let items = read_many(
            db,
            "SELECT json_object('source_key',source_key,'task',task,
                     'projects',json_group_array(project))
             FROM purchase_locations
             WHERE NOT EXISTS(SELECT 1 FROM archived_tasks a WHERE a.task=purchase_locations.task AND a.project=purchase_locations.project) AND source_key NOT IN (SELECT source_key FROM closed_sources) AND source_key IN (
                SELECT 'estore:' || json_extract(f.value,'$.id')
                FROM feed CROSS JOIN json_each(feed.payload,'$.rows') f
             )
             GROUP BY source_key,task ORDER BY source_key",
            [],
        )?;
        return Ok(json!({"items":items}));
    }
    let mut items = read_many(
        db,
        "SELECT json_object('source_key', source.source_key,
          'managed',EXISTS(SELECT 1 FROM tender_states t WHERE t.source_key=source.source_key AND t.state!='research'),
          'archived',source.source_key IN (SELECT source_key FROM closed_sources),
          'purchase', json((SELECT json_object('id',i.purchase,'profile',i.profile,'revision',c.revision,
            'title',json_extract(c.body,'$.title'),
            'url',json_extract(c.body,'$.url'),'stage',c.stage,
            'decision',json_extract(c.body,'$.decision'),
            'product',json_extract(c.body,'$.product'),'plan',json_extract(c.body,'$.plan'),'price_kopecks',json_extract(c.body,'$.price_kopecks'),
            'delivery_date',json_extract(c.body,'$.delivery_date'),
            'result',json_extract(c.body,'$.result'))
           FROM purchase_identities i JOIN cards c ON c.profile=i.profile AND c.purchase=i.purchase AND c.revision=(
             SELECT max(n.revision) FROM cards n WHERE n.profile=i.profile AND n.purchase=i.purchase)
           WHERE i.source_key=source.source_key ORDER BY i.profile!='local',i.profile LIMIT 1)),
          'links',json((SELECT json_group_array(json_object('task',l.task,'project',l.project,'id',l.purchase))
             FROM purchase_locations l WHERE l.source_key=source.source_key AND NOT EXISTS(SELECT 1 FROM archived_tasks a WHERE a.task=l.task AND a.project=l.project) AND source.source_key NOT IN (SELECT source_key FROM closed_sources))),
          'archived_projects',json((SELECT json_group_array(l.project) FROM purchase_locations l JOIN archived_tasks a ON a.task=l.task AND a.project=l.project WHERE l.source_key=source.source_key)),
          'excluded_projects',json((SELECT json_group_array(project) FROM (
            SELECT b.project FROM purchase_boards b WHERE b.source_key=source.source_key AND b.excluded=1
            UNION SELECT l.project FROM purchase_locations l JOIN archived_tasks a ON a.task=l.task AND a.project=l.project WHERE l.source_key=source.source_key))),
          'in_research',source.source_key NOT IN (SELECT source_key FROM closed_sources) AND EXISTS(SELECT 1 FROM purchase_identities i JOIN research r USING(profile,purchase)
            WHERE i.source_key=source.source_key AND NOT EXISTS (
              SELECT 1 FROM research_transfers t WHERE t.source_key=i.source_key)),
          'physical_links', json((SELECT json_group_array(json(entry)) FROM (
           SELECT json_object('task',l.task,'project',l.project,'id',l.purchase) AS entry
           FROM purchase_identities i JOIN kanzo_links l ON l.profile=i.profile AND l.purchase=i.purchase
           WHERE i.source_key=source.source_key ORDER BY l.project!='zakupki',l.task))))
         FROM (SELECT DISTINCT source_key FROM purchase_identities) source
         WHERE (?1 IS NULL OR source.source_key=(
            SELECT i.source_key FROM kanzo_links l JOIN purchase_identities i
            ON i.profile=l.profile AND i.purchase=l.purchase WHERE l.task=?1))
           AND (?2 IS NULL OR source.source_key=(
            SELECT i.source_key FROM purchase_identities i WHERE i.profile=?2 AND i.purchase=?3))",
        params![v["task"].as_i64(), v["profile"].as_str(), v["id"].as_str()],
    )?;
    for group in &mut items {
        if !group["purchase"]["stage"]
            .as_str()
            .is_some_and(research_stage)
            && !db.query_row("SELECT EXISTS(SELECT 1 FROM tender_states WHERE source_key=?1 AND state IN ('approved','submitted','won','executing'))",[group["source_key"].as_str()],|r|r.get::<_,bool>(0))? {
            group["in_research"] = json!(0);
        }
        let card = &mut group["purchase"];
        if card["plan"].is_object() {
            super::workflow::decorate(db, card)?;
            card.as_object_mut().unwrap().remove("profile");
        }
    }
    let archived_tasks=db.prepare("SELECT a.task FROM archived_tasks a WHERE NOT EXISTS(SELECT 1 FROM kanzo_links k WHERE k.task=a.task AND k.project!=a.project)")?.query_map([],|r|r.get::<_,i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"items":items,"archived_tasks":archived_tasks}))
}

pub fn membership(db: &Connection, op: &str, data: Value) -> Result<Value> {
    let project = data["project"]
        .as_str()
        .filter(|value| valid_key(value) && *value != "zakupki")
        .ok_or_else(|| bad("Выберите дополнительную доску"))?;
    if op == "purchase_board_clear" {
        db.execute("DELETE FROM archived_tasks WHERE project=?1", [project])?;
        db.execute("DELETE FROM purchase_boards WHERE project=?1", [project])?;
        return Ok(json!({"ok":true}));
    }
    let group = groups(db, data.clone())?;
    let source = group["items"][0]["source_key"]
        .as_str()
        .ok_or(Fault::Missing)?;
    let task = group["items"][0]["links"]
        .as_array()
        .and_then(|links| links.iter().find(|link| link["project"] == "zakupki"))
        .and_then(|link| link["task"].as_i64())
        .context("У закупки нет основной карточки")?;
    let tx = db.unchecked_transaction()?;
    if op == "purchase_board_add" {
        ensure!(
            data["profile"].is_string() && data["id"].is_string(),
            Fault::Missing
        );
        ensure!(data["automatic"] != true, bad("Выберите доску явно"));
        ensure!(
            !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM archived_tasks WHERE task=?1 AND project=?2)",
                params![task, project],
                |row| row.get::<_, bool>(0)
            )?,
            bad("Верните карточку из архива этой доски")
        );
        tx.execute(
            "INSERT INTO purchase_boards(source_key,project) VALUES(?1,?2)
                ON CONFLICT(source_key,project) DO UPDATE SET excluded=0",
            params![source, project],
        )?;
        if data["move_from_research"] == true {
            ensure!(
                group["items"][0]["in_research"] == 1,
                bad("Карточка уже не в исследованиях")
            );
            tx.execute(
                "INSERT INTO research_transfers(source_key, project) VALUES(?1,?2)",
                params![source, project],
            )?;
        }
    } else {
        ensure!(data["task"].as_i64() == Some(task), Fault::Missing);
        tx.execute(
            "DELETE FROM research_transfers WHERE source_key=?1 AND project=?2",
            params![source, project],
        )?;
        tx.execute(
            "UPDATE purchase_boards SET excluded=1 WHERE source_key=?1 AND project=?2",
            params![source, project],
        )?;
    }
    tx.commit()?;
    let included = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM purchase_boards WHERE source_key=?1 AND project=?2 AND excluded=0)",
        params![source,project],
        |row| row.get::<_, bool>(0),
    )?;
    Ok(json!({"task":task,"project":project,"included":included}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_uses_the_public_procedure_and_respects_external_links() {
        assert_eq!(
            source_key(
                "http://estore.gz-spb.ru/electronicshop/procedure/form/view/123/",
                "old"
            ),
            source_key(
                "https://estore.gz-spb.ru/electronicshop/procedure/form/view/123?view=1",
                "123"
            )
        );
        assert_ne!(
            source_key("https://example.org/tenders#123", "123"),
            source_key("https://example.org/tenders#456", "123")
        );
        assert_ne!(
            source_key("https://example.org/catalog", "123"),
            source_key("https://example.org/catalog", "456")
        );
    }
}
