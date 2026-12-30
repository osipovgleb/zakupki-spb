use super::*;

pub fn archive(db: &Connection, op: &str, v: Value) -> Result<Value> {
    if op == "archive_list" {
        let items=read_many(db,"SELECT json_object('task',p.task,'id',i.purchase,'title',json_extract(c.body,'$.title'),
          'tender',coalesce(json_extract(c.body,'$.plan.tender'),(SELECT x.purchase FROM research_links x WHERE x.profile=i.profile AND x.related=i.purchase LIMIT 1)),
          'manual_project','zakupki','manual',EXISTS(SELECT 1 FROM archived_tasks a WHERE a.task=p.task AND a.project='zakupki'),
          'removed',json_extract(c.body,'$.plan.status')='removed',
          'stage',c.stage,'revision',c.revision,'plan',json_extract(c.body,'$.plan'),'projects',json((SELECT json_group_array(l.project) FROM purchase_locations l WHERE l.source_key=i.source_key)))
          FROM purchase_primary p JOIN kanzo_links k USING(task) JOIN purchase_identities i ON i.profile=k.profile AND i.purchase=k.purchase
          JOIN cards c ON c.profile=i.profile AND c.purchase=i.purchase
          WHERE i.source_key IN (SELECT source_key FROM closed_sources) AND c.revision=(SELECT max(revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase)
          UNION ALL SELECT json_object('task',a.task,'id',(SELECT purchase FROM kanzo_links k WHERE k.task=a.task),'title',a.title,'manual',1,'projects',json_array(a.project))
          FROM archived_tasks a WHERE NOT EXISTS(SELECT 1 FROM purchase_primary p WHERE p.task=a.task AND (a.project='zakupki' OR p.source_key IN (SELECT source_key FROM closed_sources)))",[])?;
        return Ok(json!({"items":items}));
    }
    let yes = v["archived"].as_bool().ok_or(Fault::Missing)?;
    let tx = db.unchecked_transaction()?;
    if op == "archive_note" {
        let note = v["note"].as_i64().ok_or(Fault::Missing)?;
        if yes {
            tx.execute("INSERT OR IGNORE INTO archived_notes(note) SELECT note FROM notes WHERE note=?1 AND revision=?2",params![note,v["revision"].as_i64()])?;
        } else {
            tx.execute("DELETE FROM archived_notes WHERE note=?1", [note])?;
        }
        ensure!(
            tx.query_row(
                "SELECT ?1 IN (SELECT note FROM cancelled_notes)",
                [note],
                |r| r.get::<_, bool>(0)
            )? == yes,
            bad("Сначала верните связанный тендер или обновите задачу")
        );
        ensure!(
            tx.execute(
                "UPDATE notes SET revision=revision+1 WHERE note=?1 AND revision=?2",
                params![note, v["revision"].as_i64()]
            )? == 1,
            Fault::Conflict
        );
    } else {
        let task = v["task"]
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or(Fault::Missing)?;
        let project = v["project"]
            .as_str()
            .filter(|s| required(s, 128))
            .ok_or(Fault::Missing)?;
        if yes {
            let title = v["title"]
                .as_str()
                .filter(|s| required(s, 12000))
                .ok_or(Fault::Missing)?;
            tx.execute(
                "INSERT OR IGNORE INTO archived_tasks VALUES(?1,?2,?3)",
                params![task, project, title],
            )?;
        } else {
            tx.execute(
                "DELETE FROM archived_tasks WHERE task=?1 AND project=?2",
                params![task, project],
            )?;
        }
    }
    tx.commit()?;
    Ok(json!({"archived":yes}))
}
