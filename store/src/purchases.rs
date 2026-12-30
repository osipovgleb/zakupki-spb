use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use url::Url;

use crate::sqlite::read_many;
use crate::{Fault, bad, valid_key};

fn source_key(link: &str, id: &str) -> String {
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

pub fn backfill(db: &Connection) -> Result<()> {
    let mut statement = db.prepare(
        "SELECT c.profile,c.purchase,json_extract(c.body,'$.url') FROM cards c
         WHERE c.revision=(SELECT max(n.revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase)",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (profile, id, url): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        record(db, &profile, &id, &url)?;
    }
    db.execute(
        "INSERT OR IGNORE INTO purchase_boards(source_key,project)
        SELECT i.source_key,l.project FROM kanzo_links l JOIN purchase_identities i
          ON i.profile=l.profile AND i.purchase=l.purchase WHERE l.project!='zakupki'",
        [],
    )?;
    Ok(())
}

pub fn groups(db: &Connection, v: Value) -> Result<Value> {
    let items = read_many(
        db,
        "SELECT json_object('source_key', source.source_key,
          'members', json((SELECT json_group_array(json_object('profile',i.profile,'id',i.purchase,
            'supplier',json_extract(p.body,'$.name'),'title',json_extract(c.body,'$.title'),
            'url',json_extract(c.body,'$.url'),'stage',c.stage,
            'decision',json_extract(c.body,'$.decision')))
           FROM purchase_identities i JOIN profiles p USING(profile)
           JOIN cards c ON c.profile=i.profile AND c.purchase=i.purchase AND c.revision=(
             SELECT max(n.revision) FROM cards n WHERE n.profile=i.profile AND n.purchase=i.purchase)
           WHERE i.source_key=source.source_key)),
          'links',json((SELECT json_group_array(json_object('task',l.task,'project',l.project,'profile',l.profile,'id',l.purchase))
             FROM purchase_locations l WHERE l.source_key=source.source_key)),
          'excluded_projects',json((SELECT json_group_array(project) FROM purchase_boards b
            WHERE b.source_key=source.source_key AND b.excluded=1)),
          'in_research',EXISTS(SELECT 1 FROM purchase_identities i JOIN research r USING(profile,purchase)
            WHERE i.source_key=source.source_key),
          'physical_links', json((SELECT json_group_array(json(entry)) FROM (
           SELECT json_object('task',l.task,'project',l.project,'profile',l.profile,'id',l.purchase) AS entry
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
    Ok(json!({"items":items}))
}

pub fn membership(db: &Connection, op: &str, data: Value) -> Result<Value> {
    let project = data["project"]
        .as_str()
        .filter(|value| valid_key(value) && *value != "zakupki")
        .ok_or_else(|| bad("Выберите дополнительную доску"))?;
    if op == "purchase_board_clear" {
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
    if op == "purchase_board_add" {
        ensure!(
            data["profile"].is_string() && data["id"].is_string(),
            Fault::Missing
        );
        ensure!(data["automatic"] != true, bad("Выберите доску явно"));
        db.execute(
            "INSERT INTO purchase_boards(source_key,project) VALUES(?1,?2)
                ON CONFLICT(source_key,project) DO UPDATE SET excluded=0",
            params![source, project],
        )?;
    } else {
        ensure!(data["task"].as_i64() == Some(task), Fault::Missing);
        db.execute(
            "UPDATE purchase_boards SET excluded=1 WHERE source_key=?1 AND project=?2",
            params![source, project],
        )?;
    }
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
