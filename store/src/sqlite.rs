//! SQLite-specific SQL lives here and in schema.sql, never in MCP or registry.
use super::{Fault, Repository, Snapshot, radar};
use anyhow::{Result, ensure};
use common::*;
use rusqlite::{Connection, OptionalExtension, Params, TransactionBehavior, params};
use serde_json::{Value, json};
use std::time::Duration;

pub struct Sqlite(pub(super) Connection);

pub(super) fn read_many(c: &Connection, sql: &str, params: impl Params) -> Result<Vec<Value>> {
    let mut stmt = c.prepare(sql)?;
    let mut rows = stmt.query(params)?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        let mut obj: Value = serde_json::from_str(&row.get::<_, String>(0)?)?;
        if row.as_ref().column_count() == 2 {
            obj["recorded_at"] = json!(row.get::<_, String>(1)?);
        }
        result.push(obj)
    }
    Ok(result)
}

fn page(mut records: Vec<Value>, offset: u32) -> Value {
    let next = (records.len() > 100).then(|| offset.saturating_add(100));
    records.truncate(100);
    json!({"items":records,"next_offset":next})
}

impl Sqlite {
    pub fn open(path: &str) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(3))?;
        const SCHEMA_VERSION: i32 = 17;
        let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(
            version == SCHEMA_VERSION
                || (version == 0
                    && !db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%')",
                        [],
                        |r| r.get::<_, bool>(0)
                    )?),
            "База версии {version} несовместима с этой сборкой. Нужна новая база."
        );
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY;")?;
        if version == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../schema.sql"))?;
            tx.execute("INSERT INTO workspaces(name) VALUES(?1)", [WORKSPACE_SCOPE])?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        // Stop accumulating the retired activity cache on existing installations.
        db.execute_batch(
            "DROP TRIGGER IF EXISTS journal_digest;
             DROP TRIGGER IF EXISTS chat_digest;
             DROP TABLE IF EXISTS changes_since_visit;",
        )?;
        db.execute_batch(include_str!("../board-fields.sql"))?;
        super::tenders::init(&db)?;
        db.execute_batch(include_str!("../authors.sql"))?;
        db.execute_batch(include_str!("../workflow.sql"))?;
        super::agents::init(&mut db)?;
        // Workers live in the parent desktop process, never across application restarts.
        db.execute("UPDATE chats SET phase='error' WHERE phase='working'", [])?;
        Ok(Self(db))
    }
    fn exists(&self, profile: &str) -> Result<()> {
        ensure!(
            self.0.query_row(
                "SELECT EXISTS(SELECT 1 FROM workspaces WHERE name=?1)",
                [profile],
                |r| r.get::<_, bool>(0)
            )?,
            Fault::Missing
        );
        Ok(())
    }
}

impl Repository for Sqlite {
    fn set_author(&mut self, source: &str) -> Result<()> {
        // The gateway supplies the channel, never the card or tool arguments.
        // Resolve an agent against the actual live chat, not the current star.
        let actor = match source {
            "ui" | "system" | "mcp" => Some(json!({"kind":source}).to_string()),
            _ => match source.strip_prefix("mcp/") {
                Some(writer) => self
                    .0
                    .query_row(
                        "SELECT json_object('kind','agent','name',c.agent) FROM chat_writers w
                     JOIN chats c USING(thread) WHERE w.writer=?1 AND c.phase='working'",
                        [writer],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .or_else(|| Some(json!({"kind":"mcp"}).to_string())),
                None => None,
            },
        };
        self.0
            .execute("UPDATE request_author SET actor=?1", [actor])?;
        Ok(())
    }
    fn registry(&self, op: &str, data: Value) -> Result<Value> {
        super::registry::command(&self.0, op, data)
    }
    fn registry_file(&mut self, job: i64, bytes: Vec<u8>) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        super::registry::save_file(&tx, job, bytes)?;
        tx.commit()?;
        Ok(())
    }
    fn read_registry_file(&self, job: i64) -> Result<(String, Vec<u8>)> {
        self.0.query_row("SELECT j.filename,f.content FROM registry_files f JOIN registry_jobs j ON f.job=j.seq WHERE f.job=?1", [job], |r| Ok((r.get(0)?,r.get(1)?)))
            .optional()?.ok_or_else(||Fault::MissingDocument.into())
    }
    fn inventory(&self) -> Result<Value> {
        super::cleanup::inventory(&self.0)
    }
    fn team(&self, op: &str, data: Value) -> Result<Value> {
        super::team::execute(&self.0, op, data)
    }
    fn schedules(&mut self, operation: super::schedules::Operation) -> Result<Value> {
        super::schedules::execute(&mut self.0, operation)
    }
    fn work(&mut self, op: &str, data: Value) -> Result<Value> {
        if op == "work_board" {
            let moves = read_many(
                &self.0,
                "SELECT json_object('key',item,'state',state,'revision',revision,'changed',changed) FROM work_state",
                [],
            )?;
            let links = read_many(
                &self.0,
                "SELECT json_object('task',task,'profile',profile,'id',purchase,'project',project) FROM kanzo_links",
                [],
            )?;
            return Ok(json!({"moves":moves,"links":links}));
        }
        let item = data["key"]
            .as_str()
            .filter(|id| {
                id.len() <= 256
                    && ["task:", "purchase:", "chat:"]
                        .iter()
                        .any(|prefix| id.starts_with(prefix))
            })
            .ok_or_else(|| super::bad("Выберите поручение"))?;
        let state = data["state"]
            .as_str()
            .filter(|s| {
                matches!(
                    *s,
                    "draft" | "working" | "question" | "ready" | "error" | "pass" | "auto"
                )
            })
            .ok_or_else(|| super::bad("Выберите колонку"))?;
        let revision = data["revision"]
            .as_u64()
            .filter(|r| *r < u32::MAX as u64)
            .ok_or(Fault::Conflict)?;
        let n = if revision == 0 {
            self.0.execute("INSERT INTO work_state VALUES(?1,?2,1,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT DO NOTHING",params![item,state])?
        } else {
            self.0.execute("UPDATE work_state SET state=?2,revision=revision+1,changed=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE item=?1 AND revision=?3",params![item,state,revision as u32])?
        };
        ensure!(n == 1, Fault::Conflict);
        Ok(json!({"revision":revision+1}))
    }
    fn chats(&mut self, operation: super::chats::Operation) -> Result<Value> {
        use super::chats::Operation;
        const COLUMNS: &str = "json_object('phase',phase,'thread',thread,'agent',agent,'revision',revision,'task',task,'model',model,'options',json(options),'subject',subject,'updated_at',updated_at,
            'archived_at',(SELECT archived_at FROM archived_chats a WHERE a.thread=chats.thread),
            'successor',(SELECT successor FROM archived_chats a WHERE a.thread=chats.thread),
            'partialHistory',(SELECT partial_history FROM archived_chats a WHERE a.successor=chats.thread),
            'previous',(SELECT thread FROM archived_chats a WHERE a.successor=chats.thread))";
        match operation {
            Operation::Overview => {
                let items = read_many(
                    &self.0,
                    &format!("SELECT {COLUMNS} FROM chats ORDER BY updated_at DESC,rowid DESC"),
                    [],
                )?;
                Ok(json!({"items":items}))
            }
            Operation::Archive { thread } => {
                let n = self.0.execute(
                    "INSERT INTO archived_chats(thread) SELECT thread FROM chats
                     WHERE thread=?1 AND phase IS NOT 'working' ON CONFLICT(thread) DO NOTHING",
                    [&thread],
                )?;
                ensure!(n == 1, super::bad("Чат недоступен, уже в архиве или агент ещё работает"));
                Ok(json!({}))
            }
            Operation::Finish { thread, phase } => {
                let n=self.0.execute("UPDATE chats SET phase=?2, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE thread=?1 AND thread NOT IN (SELECT thread FROM archived_chats)",params![thread,phase])?;
                ensure!(n == 1, super::bad("Чат не найден"));
                Ok(json!({}))
            }
            Operation::List { task, offset, archived } => {
                let items = read_many(
                    &self.0,
                    &format!(
                        "SELECT {COLUMNS} FROM chats WHERE (?1 IS NULL OR task=?1)
                         AND (thread IN (SELECT thread FROM archived_chats))=?3
                         ORDER BY updated_at DESC,rowid DESC LIMIT 101 OFFSET ?2"
                    ),
                    params![task, offset, archived],
                )?;
                Ok(page(items, offset))
            }
            Operation::Get { thread, before } => {
                let mut chat = read_many(
                    &self.0,
                    &format!("SELECT {COLUMNS} FROM chats WHERE thread=?1"),
                    [&thread],
                )?
                .pop()
                .ok_or_else(|| super::bad("Чат не найден"))?;
                let mut rows=read_many(&self.0,"WITH RECURSIVE history(thread) AS (
                        SELECT ?1 UNION SELECT a.thread FROM archived_chats a JOIN history h ON a.successor=h.thread
                    ) SELECT json_object('seq',seq,'thread',thread,'role',role,'text',message,'created_at',created_at,'speaker',agent)
                    FROM chat_messages LEFT JOIN chat_speakers USING(seq) WHERE thread IN history
                    AND (?2 IS NULL OR seq<?2) ORDER BY seq DESC LIMIT 51",params![thread,before])?;
                chat["more"] = json!(rows.len() > 50);
                rows.truncate(50);
                rows.reverse();
                chat["messages"] = json!(rows);
                Ok(chat)
            }
            Operation::Start {
                thread,
                previous,
                partial_history,
                writer,
                agent,
                revision,
                task,
                model,
                options,
                message,
            } => {
                let tx = self
                    .0
                    .transaction_with_behavior(TransactionBehavior::Immediate)?;
                let subject: String = message.chars().take(120).collect();
                let inserted=tx.execute("INSERT INTO chats(thread,agent,revision,task,model,subject,options,phase) VALUES (?1,?2,?3,?4,?5,?6,?7,'working') ON CONFLICT DO NOTHING",params![thread,agent,revision,task,model,subject,serde_json::to_string(&options)?])?;
                ensure!(inserted == 1, Fault::Conflict);
                if let Some(source) = previous {
                    let linked = tx.execute(
                        "UPDATE archived_chats SET successor=?1,partial_history=?5 WHERE thread=?2 AND successor IS NULL
                         AND EXISTS(SELECT 1 FROM chats WHERE thread=?2 AND agent=?3 AND task IS ?4)",
                        params![thread, source, agent, task, partial_history],
                    )?;
                    ensure!(linked == 1, Fault::Conflict);
                }
                if let Some(writer) = writer {
                    tx.execute(
                        "INSERT INTO chat_writers VALUES(?1,?2)",
                        params![thread, writer],
                    )?;
                }
                tx.execute(
                    "INSERT INTO chat_messages(thread,role,message) VALUES(?1,'user',?2)",
                    params![thread, message],
                )?;
                tx.commit()?;
                Ok(json!({"thread":thread}))
            }
            Operation::Append {
                thread,
                writer,
                role,
                speaker,
                message,
            } => {
                let tx = self
                    .0
                    .transaction_with_behavior(TransactionBehavior::Immediate)?;
                let count=tx.execute("UPDATE chats SET phase=CASE WHEN ?2='user' THEN 'working' ELSE phase END, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE thread=?1 AND thread NOT IN (SELECT thread FROM archived_chats)",params![thread,role])?;
                ensure!(count == 1, super::bad("Чат не найден"));
                if let Some(writer) = writer {
                    tx.execute(
                        "INSERT INTO chat_writers VALUES(?1,?2)
                        ON CONFLICT(thread) DO UPDATE SET writer=excluded.writer",
                        params![thread, writer],
                    )?;
                }
                tx.execute(
                    "INSERT INTO chat_messages(thread,role,message) VALUES(?1,?2,?3)",
                    params![thread, role, message],
                )?;
                if let Some(name) = speaker {
                    tx.execute(
                        "INSERT INTO chat_speakers(seq,agent) VALUES(?1,?2)",
                        params![tx.last_insert_rowid(), name],
                    )?;
                }
                tx.commit()?;
                Ok(json!({"thread":thread}))
            }
        }
    }

    fn feed(&mut self, op: &str, data: Value) -> Result<Value> {
        if op == "feed_take" {
            return super::tenders::take(&mut self.0, data);
        }
        radar::feed(&self.0, op, data)
    }
    fn research(&mut self, op: &str, data: Value) -> Result<Value> {
        if op.starts_with("research_") {
            radar::research(&mut self.0, op, data)
        } else {
            super::workflow::command(&mut self.0, op, data)
        }
    }
    fn search(&self, request: WorkspaceSearch) -> Result<Value> {
        super::lookup::search(&self.0, &request)
    }
    fn settings(&self, kind: &str) -> Result<Value> {
        let items = read_many(
            &self.0,
            "SELECT body FROM workspace_settings WHERE kind=?1 ORDER BY name",
            [kind],
        )?;
        Ok(json!({"items":items}))
    }
    fn setting(&self, kind: &str, name: &str) -> Result<Option<Value>> {
        let raw: Option<String> = self
            .0
            .query_row(
                "SELECT body FROM workspace_settings WHERE kind=?1 AND name=?2",
                params![kind, name],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
    }
    fn save_setting(&mut self, kind: &str, mut body: Value) -> Result<Value> {
        let old = body["revision"].as_u64().ok_or(Fault::Conflict)?;
        ensure!(old < u32::MAX as u64, Fault::Conflict);
        body["revision"] = json!(old + 1);
        let name = body["name"].as_str().unwrap_or("").trim().to_owned();
        body["name"] = json!(name);
        let data = serde_json::to_string(&body)?;
        let n = if old == 0 {
            self.0.execute("INSERT INTO workspace_settings(kind,name,revision,body) VALUES(?1,?2,1,?3) ON CONFLICT DO NOTHING",params![kind,name,data])?
        } else {
            self.0.execute("UPDATE workspace_settings SET body=?3, revision=revision+1 WHERE kind=?1 AND name=?2 AND revision=?4",params![kind,name,data,old as u32])?
        };
        ensure!(n == 1, Fault::Conflict);
        Ok(body)
    }
    fn link(
        &mut self,
        k: CardKey,
        project: &str,
        task: Option<i64>,
        previous: Option<i64>,
    ) -> Result<Value> {
        super::workflow::active(&self.0, &k.profile, &k.id)?;
        if let Some(id) = task {
            let n=self.0.execute("INSERT INTO kanzo_links(task,profile,purchase,project) SELECT ?1,?2,?3,?5 WHERE EXISTS (SELECT 1 FROM cards WHERE profile=?2 AND purchase=?3) ON CONFLICT(profile,purchase,project) DO UPDATE SET task=excluded.task WHERE kanzo_links.task=?4",params![id,k.profile,k.id,previous,project])?;
            ensure!(n == 1, Fault::Conflict);
        }
        let id = self
            .0
            .query_row(
                "SELECT l.task FROM purchase_identities i JOIN purchase_identities sibling USING(source_key)
                 JOIN kanzo_links l ON l.profile=sibling.profile AND l.purchase=sibling.purchase
                 WHERE i.profile=?1 AND i.purchase=?2 AND l.project=?3 ORDER BY l.task LIMIT 1",
                params![k.profile, k.id, project],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        Ok(json!({"task":id}))
    }
    fn context(&self, task: i64) -> Result<Value> {
        let card=read_many(&self.0,"SELECT c.body,c.recorded_at FROM cards c JOIN kanzo_links l ON l.profile=c.profile AND l.purchase=c.purchase WHERE l.task=?1 ORDER BY c.revision DESC LIMIT 1",[task])?.pop();
        let runs = read_many(
            &self.0,
            "SELECT body, recorded_at FROM agent_runs WHERE task=?1 ORDER BY seq DESC LIMIT 20",
            [task],
        )?;
        let tender = if let Some(card) = &card {
            super::tenders::get(
                &self.0,
                card["profile"].as_str().unwrap_or_default(),
                card["id"].as_str().unwrap_or_default(),
            )?
        } else {
            None
        };
        let documents = if let Some(card) = &card {
            self.documents(Documents {
                profile: card["profile"].as_str().map(str::to_owned),
                id: card["id"].as_str().map(str::to_owned),
                offset: 0,
            })?
        } else {
            json!({"items":[],"next_offset":null})
        };
        Ok(
            json!({"card":card,"tender":tender,"runs":runs,"documents":documents["items"],"documents_next_offset":documents["next_offset"]}),
        )
    }
    fn save_run(&mut self, task: i64, body: Value) -> Result<Value> {
        self.0.execute(
            "INSERT INTO agent_runs(task,body) VALUES(?1,?2)",
            params![task, serde_json::to_string(&body)?],
        )?;
        Ok(json!({"run":self.0.last_insert_rowid()}))
    }
    fn prices(&self, p: ProfilePage) -> Result<Value> {
        self.exists(&p.profile)?;
        Ok(page(
            read_many(
                &self.0,
                "SELECT body FROM prices WHERE profile=?1 ORDER BY sku LIMIT 101 OFFSET ?2",
                params![p.profile, p.offset],
            )?,
            p.offset,
        ))
    }
    fn set_prices(&mut self, p: PriceBatch) -> Result<Value> {
        self.exists(&p.profile)?;
        let tx = self.0.transaction()?;
        for item in &p.items {
            tx.execute("INSERT INTO prices(profile,sku,body) VALUES(?1,?2,?3) ON CONFLICT(profile,sku) DO UPDATE SET body=excluded.body",
                params![p.profile,item.sku,serde_json::to_string(item)?])?;
        }
        tx.commit()?;
        Ok(json!({"updated":p.items.len()}))
    }
    fn feedback(&self, p: ProfilePage) -> Result<Value> {
        self.exists(&p.profile)?;
        Ok(page(
            read_many(
                &self.0,
                "SELECT body,recorded_at FROM feedback WHERE profile=?1 ORDER BY seq DESC LIMIT 101 OFFSET ?2",
                params![p.profile, p.offset],
            )?,
            p.offset,
        ))
    }
    fn add_feedback(&mut self, f: Feedback) -> Result<Value> {
        self.exists(&f.profile)?;
        self.0.execute(
            "INSERT INTO feedback(profile,body) VALUES(?1,?2)",
            params![f.profile, serde_json::to_string(&f)?],
        )?;
        Ok(json!({"event":self.0.last_insert_rowid()}))
    }
    fn record(&mut self, events: Vec<Snapshot>) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for e in events {
            super::registry::observe(&tx, &e)?;
            let body = serde_json::to_string(&e.data)?;
            tx.execute("INSERT INTO snapshots(purchase,kind,observed_at,body)
              SELECT ?1,?2,?3,?4 WHERE ?4 IS NOT (SELECT body FROM snapshots WHERE purchase=?1 AND kind=?2 ORDER BY seq DESC LIMIT 1)",
                params![e.id,e.kind,e.observed_at,body])?;
        }
        tx.commit()?;
        Ok(())
    }
    fn history(&self, q: History) -> Result<Value> {
        let entries=read_many(&self.0,"SELECT json_object('kind',kind,'observed_at',observed_at,'data',json(body))
            FROM snapshots WHERE purchase=?1 AND (?2 IS NULL OR kind=?2) ORDER BY seq DESC LIMIT ?3 OFFSET ?4",
            params![q.id,q.kind,q.limit.unwrap_or(10),q.offset])?;
        Ok(json!({"items":entries}))
    }
    fn board(&self, b: Board) -> Result<Value> {
        self.exists(&b.profile)?;
        let filter = b
            .stage
            .map(|s| json!(s).as_str().unwrap_or_default().to_owned());
        let rows=read_many(&self.0,"SELECT c.body,c.recorded_at FROM cards c WHERE c.profile=?1
            AND c.revision=(SELECT max(d.revision) FROM cards d WHERE d.profile=c.profile AND d.purchase=c.purchase)
            AND NOT EXISTS(SELECT 1 FROM purchase_identities i WHERE i.profile=c.profile AND i.purchase=c.purchase AND i.source_key IN (SELECT source_key FROM closed_sources))
            AND (?2 IS NULL OR c.stage=?2) ORDER BY c.recorded_at DESC, c.purchase LIMIT 101 OFFSET ?3",
            params![b.profile,filter,b.offset])?;
        Ok(page(rows, b.offset))
    }
    fn card_history(&self, k: CardKey) -> Result<Value> {
        let items = read_many(
            &self.0,
            "SELECT body,recorded_at FROM cards WHERE profile=?1 AND purchase=?2 ORDER BY revision DESC LIMIT 100",
            params![k.profile, k.id],
        )?;
        ensure!(!items.is_empty(), Fault::Missing);
        // Keep items round-trippable by card_save without author fields.
        let changes = read_many(
            &self.0,
            "SELECT change FROM card_changes WHERE profile=?1 AND purchase=?2 ORDER BY revision DESC LIMIT 100",
            params![k.profile, k.id],
        )?;
        Ok(json!({"items":items,"changes":changes}))
    }
    fn save_card(&mut self, c: Card) -> Result<Value> {
        self.exists(&c.profile)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        super::workflow::check_edit(&tx, &c)?;
        let saved = insert_card(&tx, c)?;
        tx.commit()?;
        Ok(saved)
    }

    fn documents(&self, q: Documents) -> Result<Value> {
        if let Some(profile) = &q.profile {
            self.exists(profile)?;
        }
        check_document_link(&self.0, q.profile.as_deref(), q.id.as_deref())?;
        let rows = read_many(&self.0,
            "SELECT json_object('document',d.document,'profile',d.profile,'id',d.purchase,
                'filename',d.filename,'kind',d.kind,'size_bytes',d.size_bytes,
                'revision',d.revision,'recorded_at',d.recorded_at,'task',l.task,
                'title',(SELECT json_extract(c.body,'$.title') FROM cards c
                    WHERE c.profile=d.profile AND c.purchase=d.purchase ORDER BY c.revision DESC LIMIT 1))
             FROM contract_documents d
             LEFT JOIN purchase_identities i ON i.profile=d.profile AND i.purchase=d.purchase
             LEFT JOIN purchase_primary l USING(source_key)
             WHERE (?1 IS NULL OR d.profile=?1) AND (?2 IS NULL OR d.purchase=?2)
             ORDER BY d.document DESC LIMIT 101 OFFSET ?3",
            params![q.profile, q.id, q.offset])?;
        Ok(page(rows, q.offset))
    }

    fn save_document(
        &mut self,
        meta: DocumentUpload,
        file: super::documents::DocumentData,
    ) -> Result<Value> {
        let size = i64::try_from(file.size)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_document_link(&tx, meta.profile.as_deref(), meta.id.as_deref())?;
        tx.execute(
            "INSERT INTO contract_documents(profile,purchase,filename,kind,storage_key,size_bytes)
            VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                meta.profile,
                meta.id,
                meta.filename,
                json!(meta.kind).as_str(),
                file.key,
                size
            ],
        )?;
        let document = tx.last_insert_rowid();
        tx.commit()?;
        Ok(
            json!({"document":document,"profile":meta.profile,"id":meta.id,"filename":meta.filename,
            "kind":meta.kind,"revision":1,"size_bytes":size}),
        )
    }

    fn document(
        &self,
        key: Option<CardKey>,
        document: i64,
    ) -> Result<(String, super::documents::DocumentData)> {
        let file = self
            .0
            .query_row(
                "SELECT filename,storage_key,size_bytes FROM contract_documents
             WHERE document=?1 AND (?2 IS NULL OR (profile=?2 AND purchase=?3))",
                params![
                    document,
                    key.as_ref().map(|k| &k.profile),
                    key.as_ref().map(|k| &k.id)
                ],
                |row| {
                    Ok((
                        row.get(0)?,
                        super::documents::DocumentData {
                            key: row.get(1)?,
                            size: u64::from(row.get::<_, u32>(2)?),
                        },
                    ))
                },
            )
            .optional()?
            .ok_or(Fault::MissingDocument)?;
        Ok(file)
    }

    fn link_document(&mut self, change: common::DocumentLink) -> Result<Value> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_document_link(&tx, change.profile.as_deref(), change.id.as_deref())?;
        let n = tx.execute(
            "UPDATE contract_documents SET profile=?1,purchase=?2,revision=revision+1
            WHERE document=?3 AND revision=?4",
            params![change.profile, change.id, change.document, change.revision],
        )?;
        ensure!(n == 1, Fault::Conflict);
        tx.commit()?;
        Ok(
            json!({"document":change.document,"revision":change.revision+1,"profile":change.profile,"id":change.id}),
        )
    }
}

fn check_document_link(db: &Connection, profile: Option<&str>, id: Option<&str>) -> Result<()> {
    if let (Some(profile), Some(id)) = (profile, id) {
        let exists = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM cards WHERE profile=?1 AND purchase=?2)",
            params![profile, id],
            |r| r.get::<_, bool>(0),
        )?;
        ensure!(exists, Fault::Missing);
    }
    Ok(())
}

pub(super) fn insert_card(tx: &Connection, mut c: Card) -> Result<Value> {
    let current: u32 = tx.query_row(
        "SELECT COALESCE(MAX(revision),0) FROM cards WHERE profile=?1 AND purchase=?2",
        params![c.profile, c.id],
        |r| r.get(0),
    )?;
    ensure!(c.revision == current, Fault::Conflict);
    c.revision = current.checked_add(1).ok_or(Fault::Conflict)?;
    tx.execute(
        "INSERT INTO cards(profile,purchase,revision,stage,body) VALUES(?1,?2,?3,?4,?5)",
        params![
            c.profile,
            c.id,
            c.revision,
            json!(c.stage).as_str(),
            serde_json::to_string(&c)?
        ],
    )?;
    super::purchases::record(tx, &c.profile, &c.id, &c.url)?;
    Ok(json!(c))
}
