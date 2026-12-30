//! Persistent work for public registry data. The single MCP worker pulls one
//! pending job at a time. A crash before commit leaves the same job pending.
use super::{Fault, Snapshot, bad, sqlite::read_many, valid_key};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn observe(db: &Connection, event: &Snapshot) -> Result<()> {
    let id = &event.id;
    let data = &event.data;
    if event.kind == "summary" {
        if data["status"] != "Подача оферт" {
            return Ok(());
        }
        let published = data["published"].as_str().unwrap_or_default();
        db.execute(
            "INSERT OR IGNORE INTO registry_jobs(purchase,kind,published) VALUES(?1,'detail',?2)",
            params![id, published],
        )?;
        if let Some(n) = data["offer_count"].as_i64() {
            // A new bid count invalidates just the offers page.
            db.execute(
                "INSERT INTO registry_jobs(purchase,kind,published,offer_count,pending)
                VALUES(?1,'offers',?2,?3,?3>0)
                ON CONFLICT(purchase,kind,remote_id,version) DO UPDATE SET
                pending=1,offer_count=?3,retry_at=0,error=NULL WHERE offer_count IS NOT ?3",
                params![id, published, n],
            )?;
        }
        return Ok(());
    }
    db.execute(
        "INSERT INTO registry_jobs(purchase,kind,checked_at,pending)
        VALUES(?1,?2,?3,0) ON CONFLICT(purchase,kind,remote_id,version)
        DO UPDATE SET checked_at=?3,pending=0,error=NULL,retry_at=0",
        params![id, event.kind, event.observed_at],
    )?;
    if event.kind == "detail" {
        db.execute(
            "UPDATE registry_jobs SET active=0 WHERE purchase=?1 AND kind='file'",
            [id],
        )?;
        for file in data["files"].as_array().into_iter().flatten() {
            let Some(remote) = file["id"].as_str() else {
                continue;
            };
            ensure!(
                !remote.is_empty()
                    && remote.len() <= 18
                    && remote.bytes().all(|c| c.is_ascii_digit()),
                bad("Неверный ID файла")
            );
            let name = file["name"].as_str().unwrap_or_default();
            let version = file["version"].as_str().unwrap_or_default();
            db.execute("INSERT INTO registry_jobs(purchase,kind,remote_id,version,filename,published)
                SELECT ?1,'file',?2,?3,?4,published FROM registry_jobs WHERE purchase=?1 AND kind='detail'
                ON CONFLICT(purchase,kind,remote_id,version) DO UPDATE SET
                active=1,filename=?4,retry_at=0",
                params![id,remote,version,name])?;
        }
    }
    Ok(())
}

pub(super) fn save_file(db: &Connection, job: i64, bytes: Vec<u8>) -> Result<()> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= common::DOCUMENT_MAX_BYTES,
        bad("Проверьте размер файла")
    );
    let updated = db.execute(
        "UPDATE registry_jobs SET pending=0,error=NULL,retry_at=0,
        checked_at=strftime('%Y-%m-%dT%H:%M:%SZ','now')
        WHERE seq=?1 AND kind='file' AND pending=1 AND active=1",
        [job],
    )?;
    ensure!(updated == 1, Fault::Conflict);
    db.execute(
        "INSERT INTO registry_files(job,content) VALUES(?1,?2)",
        params![job, bytes],
    )?;
    Ok(())
}

fn cached(db: &Connection, id: &str) -> Result<Value> {
    ensure!(valid_key(id), bad("Неверный ID закупки"));
    let excluded = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM feed_exclusions WHERE purchase=?1)",
        [id],
        |r| r.get::<_, bool>(0),
    )?;
    let mut result = json!({"id":id,"excluded":excluded});
    for kind in ["summary", "detail", "offers"] {
        let row = db
            .query_row(
                "SELECT seq,observed_at,body FROM snapshots WHERE purchase=?1 AND kind=?2
            ORDER BY seq DESC LIMIT 1",
                params![id, kind],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((seq, observed_at, body)) = row {
            result[kind] = serde_json::from_str(&body)?;
            result[kind]["revision"] = json!(seq);
            result[kind]["observed_at"] = json!(observed_at);
        }
    }
    let jobs = read_many(
        db,
        "SELECT json_object('kind',kind,'checked_at',checked_at,'pending',pending,'error',error)
        FROM registry_jobs WHERE purchase=?1 AND kind!='file'",
        [id],
    )?;
    for job in jobs {
        let kind = job["kind"].as_str().unwrap();
        result["sync"][kind] = job.clone();
    }
    if let Some(files) = result
        .get_mut("detail")
        .and_then(|d| d["files"].as_array_mut())
    {
        for file in files {
            let local=db.query_row("SELECT j.seq,length(f.content),j.error FROM registry_jobs j
                LEFT JOIN registry_files f ON j.seq=f.job
                WHERE j.purchase=?1 AND j.kind='file' AND j.remote_id=?2 AND j.version=?3 AND j.active=1",
                params![id,file["id"].as_str(),file["version"].as_str()],|r|
                Ok((r.get::<_,i64>(0)?,r.get::<_,Option<i64>>(1)?,r.get::<_,Option<String>>(2)?))).optional()?;
            if let Some((job, size, error)) = local {
                if let Some(size) = size {
                    file["local_id"] = json!(job);
                    file["size_bytes"] = json!(size);
                }
                if let Some(error) = error {
                    file["error"] = json!(error);
                }
            }
        }
    }
    Ok(result)
}

// Empty selection discovers labels. Otherwise return just the selected values
// for the whole feed, so sorting can happen before the UI paginates.
fn columns(db: &Connection, data: Value) -> Result<Value> {
    let keys: BTreeSet<String> = serde_json::from_value(data["columns"].clone()).map_err(bad)?;
    let discover = keys.is_empty();
    let sections = discover || keys.iter().any(|k| k.starts_with("field:"));
    let mut fields = BTreeSet::new();
    let mut rows = json!({});
    let mut stmt = db.prepare(
        "SELECT s.purchase,s.body,json_extract(f.value,'$.offer_count')
         FROM feed CROSS JOIN json_each(feed.payload,'$.rows') f
         JOIN snapshots s ON s.seq=(
            SELECT seq FROM snapshots WHERE purchase=json_extract(f.value,'$.id')
              AND kind=?1 ORDER BY seq DESC LIMIT 1
         )",
    )?;
    for kind in ["detail", "offers"] {
        if kind == "offers" && !keys.contains("lowest_on_page")
            || kind == "detail" && keys.len() == 1 && keys.contains("lowest_on_page")
        {
            continue;
        }
        let mut snapshots = stmt.query([kind])?;
        while let Some(row) = snapshots.next()? {
            let id = row.get::<_, String>(0)?;
            let card: Value = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
            if kind == "offers" {
                // The count in the feed can advance before the new bids arrive.
                if let Some(count) = row.get::<_, Option<i64>>(2)?
                    && count > 0
                    && card["offers_on_page"] == count
                {
                    rows[&id]["lowest_on_page"] = card["lowest_on_page"].clone();
                }
                continue;
            }
            if sections {
                for section in card["sections"].as_array().into_iter().flatten() {
                    let title = section["title"].as_str().unwrap_or_default();
                    for field in section["fields"].as_array().into_iter().flatten() {
                        let Some(label) = field["label"].as_str() else {
                            continue;
                        };
                        let key = format!("field:{title}\n{label}");
                        if discover {
                            fields.insert(key);
                        } else if keys.contains(&key) {
                            rows[&id][key] = field["value"].clone();
                        }
                    }
                }
            }
            for key in &keys {
                let k = key.as_str();
                let value = match k {
                    "delivery_place" | "delivery_period" | "description" | "contract_deadline" => {
                        card[k].clone()
                    }
                    "item_count" | "file_count" => {
                        let list = if k == "item_count" { "items" } else { "files" };
                        json!(card[list].as_array().map(Vec::len))
                    }
                    "items" | "files" | "okpd2" | "ktru" | "kkn" | "mnn" => {
                        let list = if k == "files" { "files" } else { "items" };
                        let attr = if k == list { "name" } else { k };
                        let mut seen = BTreeSet::new();
                        let values = card[list]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|item| item[attr].as_str())
                            .filter(|v| !v.is_empty() && seen.insert(*v))
                            .collect::<Vec<_>>();
                        json!(values.join(" · "))
                    }
                    _ => continue,
                };
                rows[&id][key] = value;
            }
        }
    }
    Ok(json!({"fields":fields,"rows":rows}))
}

pub(super) fn command(db: &Connection, op: &str, data: Value) -> Result<Value> {
    match op {
        "registry_columns" => columns(db, data),
        "detail_cached" => cached(db, data["id"].as_str().unwrap_or_default()),
        "registry_next" => {
            let row = db
                .query_row(
                    "SELECT json_object('job',seq,'id',purchase,'kind',kind,'remote_id',remote_id)
                FROM registry_jobs WHERE pending=1 AND active=1 AND retry_at<=unixepoch()
                AND purchase NOT IN (SELECT purchase FROM feed_exclusions)
                ORDER BY (kind=?1) DESC,published DESC,seq LIMIT 1",
                    [data["prefer"].as_str()],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            Ok(serde_json::from_str(row.as_deref().unwrap_or("null"))?)
        }
        "registry_failure" => {
            db.execute("UPDATE registry_jobs SET retry_at=unixepoch()+CASE WHEN error IS NULL THEN 60 ELSE 900 END,
                error=?2 WHERE seq=?1 AND pending=1",
                params![data["job"].as_i64(),data["message"].as_str()])?;
            Ok(json!({"ok":true}))
        }
        "registry_progress" => {
            let rows=read_many(db,"SELECT json_object('kind',kind,'total',count(*),'ready',sum(pending=0),'failed',sum(error IS NOT NULL))
                FROM registry_jobs WHERE active=1 AND (kind!='offers' OR offer_count>0)
                AND purchase NOT IN (SELECT purchase FROM feed_exclusions)
                AND purchase IN (SELECT json_extract(value,'$.id') FROM feed,json_each(feed.payload,'$.rows'))
                GROUP BY kind",[])?;
            let version = db.query_row("SELECT coalesce(max(seq),0) FROM snapshots", [], |r| {
                r.get::<_, i64>(0)
            })?;
            let mut progress = json!({"version":version});
            for row in rows {
                let kind = row["kind"].as_str().unwrap().to_owned();
                progress[kind] = row;
            }
            Ok(progress)
        }
        _ => Err(Fault::Missing.into()),
    }
}

#[cfg(test)]
mod tests {
    use crate::{Repository, handle, sqlite::Sqlite};
    use serde_json::{Value, json};

    fn record(db: &mut Sqlite, kind: &str, row: Value, second: u8) {
        let time = format!("2026-12-30T01:00:{second:02}Z");
        handle(
            db,
            "observe",
            json!({"kind":kind,"rows":[row],"observed_at":time}),
        )
        .unwrap();
    }
    fn next(db: &mut Sqlite, prefer: &str) -> Value {
        handle(db, "registry_next", json!({"prefer":prefer})).unwrap()
    }
    fn read(db: &mut Sqlite) -> Value {
        handle(db, "detail_cached", json!({"id":"97"})).unwrap()
    }

    #[test]
    fn archive_pauses_details_bids_and_files_even_after_a_new_snapshot() {
        let mut db = Sqlite::open(":memory:").unwrap();
        let mut row = json!({"id":"97","status":"Подача оферт","offer_count":1});
        record(&mut db, "summary", row.clone(), 1);
        let feed = json!({"rows":[row],"total":1});
        handle(&mut db, "feed_replace", feed.clone()).unwrap();
        assert_eq!(next(&mut db, "offers")["id"], "97");
        handle(&mut db, "feed_exclude", json!({"id":"97","excluded":true})).unwrap();
        assert!(next(&mut db, "detail").is_null());
        row["offer_count"] = json!(2);
        record(&mut db, "summary", row.clone(), 2);
        record(
            &mut db,
            "detail",
            json!({"id":"97","files":[{"id":"99","name":"ТЗ"}]}),
            3,
        );
        for kind in ["offers", "file", "detail"] {
            assert!(next(&mut db, kind).is_null());
        }
        assert_eq!(read(&mut db)["excluded"], true);
        handle(&mut db, "feed_replace", json!({"rows":[],"total":0})).unwrap();
        assert_eq!(
            handle(&mut db, "feed_read", json!({})).unwrap()["excluded"],
            feed["rows"]
        );
        handle(&mut db, "feed_replace", json!({"rows":[row],"total":1})).unwrap();
        assert_eq!(
            handle(&mut db, "feed_read", json!({})).unwrap()["data"]["rows"],
            json!([])
        );
        assert!(handle(&mut db, "feed_take", json!({"id":"97"})).is_err());
        handle(&mut db, "feed_exclude", json!({"id":"97","excluded":false})).unwrap();
        assert_eq!(
            handle(&mut db, "feed_read", json!({})).unwrap()["data"]["rows"][0]["offer_count"],
            2
        );
        assert_eq!(next(&mut db, "file")["kind"], "file");
        assert_eq!(next(&mut db, "offers")["kind"], "offers");
    }

    #[test]
    fn feed_columns_use_latest_active_snapshots_and_requested_fields_only() {
        let mut db = Sqlite::open(":memory:").unwrap();
        handle(
            &mut db,
            "feed_replace",
            json!({"rows":[{"id":"97","offer_count":1},{"id":"98","offer_count":2}],"total":2}),
        )
        .unwrap();
        record(
            &mut db,
            "detail",
            json!({"id":"96","delivery_place":"outside"}),
            1,
        );
        record(
            &mut db,
            "detail",
            json!({"id":"97","delivery_place":"old"}),
            2,
        );
        record(
            &mut db,
            "detail",
            json!({"id":"97","delivery_place":"new","files":[],
            "items":[{"name":"a","okpd2":"11"},{"name":"b","okpd2":"11"}],
            "sections":[{"title":"Заказчик","fields":[{"label":"Адрес","value":"А"}]},
                        {"title":"Поставка","fields":[{"label":"Адрес","value":"Б"}]}]}),
            3,
        );
        record(
            &mut db,
            "offers",
            json!({"id":"97","offers_on_page":1,"lowest_on_page":"9.00"}),
            4,
        );
        record(
            &mut db,
            "offers",
            json!({"id":"98","offers_on_page":1,"lowest_on_page":"8.00"}),
            5,
        );
        let catalog = handle(&mut db, "registry_columns", json!({"columns":[]})).unwrap();
        assert_eq!(catalog["fields"].as_array().unwrap().len(), 2);
        assert_eq!(catalog["rows"], json!({}));
        let result=handle(&mut db,"registry_columns",json!({"columns":[
            "delivery_place","item_count","file_count","okpd2","lowest_on_page","field:Поставка\nАдрес"
        ]})).unwrap();
        assert_eq!(
            result["rows"],
            json!({"97":{"delivery_place":"new","item_count":2,
            "file_count":0,"okpd2":"11","lowest_on_page":"9.00","field:Поставка\nАдрес":"Б"}})
        );
    }

    #[test]
    fn public_document_search_tracks_the_latest_snapshot_without_copying_attachments() {
        let mut db = Sqlite::open(":memory:").unwrap();
        let search = |db: &mut Sqlite, query: &str| {
            handle(
                db,
                "workspace_search",
                json!({"kind":"registry_documents","query":query}),
            )
            .unwrap()["registry_documents"]["items"]
                .clone()
        };
        let mut detail = json!({"id":"97","number":"1234","title":"Бумага",
            "files":[{"id":"37","version":"a","name":"Счёт.xlsx","url":"https://example.org/37"}]});
        record(&mut db, "detail", detail.clone(), 1);
        let key = next(&mut db, "file")["job"].as_i64().unwrap();
        let original = search(&mut db, "бумага №1234 СЧЕТ");
        assert_eq!(original[0]["url"], "https://example.org/37");
        assert!(original[0]["local_id"].is_null());
        db.registry_file(key, vec![1, 2, 3]).unwrap();
        let files = search(&mut db, "97");
        assert_eq!(files[0]["local_id"], key);
        assert_eq!(files[0]["size_bytes"], 3);
        assert!(files[0].get("content").is_none());
        assert_eq!(
            handle(&mut db, "workspace_search", json!({"kind":"contracts"})).unwrap()["contracts"]
                ["items"],
            json!([])
        );
        detail["files"][0]["version"] = json!("b");
        record(&mut db, "detail", detail.clone(), 2);
        let updated = search(&mut db, "");
        assert_eq!(updated.as_array().unwrap().len(), 1);
        assert!(updated[0]["local_id"].is_null());
        detail["files"] = json!([]);
        record(&mut db, "detail", detail, 3);
        assert_eq!(search(&mut db, ""), json!([]));
    }

    #[test]
    fn automatic_queue_retries_skips_duplicates_and_keeps_public_files_separate() {
        let mut db = Sqlite::open(":memory:").unwrap();
        let row = json!({"id":"97","number":"1234","published":"2026-12-29T21:47","status":"Подача оферт","offer_count":0});
        record(&mut db, "summary", row.clone(), 1);
        handle(&mut db, "feed_replace", json!({"rows":[row],"total":1})).unwrap();
        let job = next(&mut db, "detail");
        assert_eq!(job["id"], "97");
        assert_eq!(job["kind"], "detail");
        assert!(read(&mut db)["detail"].is_null());
        handle(
            &mut db,
            "registry_failure",
            json!({"job":job["job"],"message":"Обрыв"}),
        )
        .unwrap();
        assert!(next(&mut db, "detail").is_null());
        assert_eq!(read(&mut db)["sync"]["detail"]["error"], "Обрыв");

        let mut detail = json!({"id":"97","number":"1234","items":[{"name":"Линия"}],"files":[{"id":"37","version":"a","name":"Контракт.pdf"}]});
        record(&mut db, "detail", detail.clone(), 2);
        let file = next(&mut db, "file");
        assert_eq!(file["remote_id"], "37");
        assert!(
            db.registry_file(job["job"].as_i64().unwrap(), vec![1])
                .is_err()
        );
        let key = file["job"].as_i64().unwrap();
        db.registry_file(key, vec![1, 2, 3]).unwrap();
        assert_eq!(
            db.read_registry_file(key).unwrap(),
            ("Контракт.pdf".into(), vec![1, 2, 3])
        );
        record(&mut db, "summary", row.clone(), 3);
        record(&mut db, "detail", detail.clone(), 4);
        assert!(next(&mut db, "file").is_null());
        let copy = read(&mut db);
        assert_eq!(copy["detail"]["files"][0]["local_id"], key);
        assert_eq!(copy["detail"]["observed_at"], "2026-12-30T01:00:02Z");
        assert_eq!(copy["sync"]["detail"]["checked_at"], "2026-12-30T01:00:04Z");
        assert!(copy["sync"]["detail"]["error"].is_null());
        assert_eq!(
            handle(&mut db, "board", json!({})).unwrap()["items"],
            json!([])
        );

        detail["files"][0]["version"] = json!("b");
        record(&mut db, "detail", detail, 5);
        assert_ne!(next(&mut db, "file")["job"], key);
        assert!(read(&mut db)["detail"]["files"][0]["local_id"].is_null());
        let progress = handle(&mut db, "registry_progress", json!({})).unwrap();
        assert_eq!(progress["file"]["total"], 1);
        assert_eq!(progress["file"]["ready"], 0);
        assert_eq!(progress["detail"]["ready"], 1);
        let mut bid = row;
        bid["offer_count"] = json!(1);
        record(&mut db, "summary", bid.clone(), 6);
        assert_eq!(next(&mut db, "offers")["kind"], "offers");
        record(&mut db, "offers", json!({"id":"97","offers_on_page":1}), 7);
        record(&mut db, "summary", bid, 8);
        assert_eq!(next(&mut db, "offers")["kind"], "file");
    }

    #[test]
    fn reopening_keeps_unfinished_jobs() {
        let path = std::env::temp_dir().join(format!("zakaz-resume-{}.sqlite", std::process::id()));
        {
            let mut db = Sqlite::open(path.to_str().unwrap()).unwrap();
            let row = json!({"id":"97","offer_count":1,"status":"Подача оферт"});
            record(&mut db, "summary", row.clone(), 0);
            handle(&mut db, "feed_replace", json!({"rows":[row],"total":1})).unwrap();
        }
        {
            let mut db = Sqlite::open(path.to_str().unwrap()).unwrap();
            assert_eq!(next(&mut db, "detail")["id"], "97");
            record(
                &mut db,
                "detail",
                json!({"id":"97","items":[{"name":"Линия"}],"files":[]}),
                1,
            );
        }
        {
            let mut db = Sqlite::open(path.to_str().unwrap()).unwrap();
            assert_eq!(next(&mut db, "detail")["kind"], "offers");
            assert_eq!(read(&mut db)["detail"]["items"][0]["name"], "Линия");
        }
        std::fs::remove_file(path).unwrap();
    }
}
