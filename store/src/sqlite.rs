//! SQLite-specific SQL lives here and in migrations/, never in MCP or registry.
use super::{Fault, Repository, Snapshot, radar};
use anyhow::{Context, Result, ensure};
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
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY;")?;
        let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(
            (0..=14).contains(&version),
            "Unsupported database version {version}"
        );
        if version == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/001.sql"))?;
            tx.commit()?;
        }
        if version < 2 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/002.sql"))?;
            tx.commit()?;
        }
        if version < 3 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/003.sql"))?;
            tx.commit()?;
        }
        if version < 4 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/004.sql"))?;
            tx.commit()?;
        }
        if version < 5 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/005.sql"))?;
            tx.commit()?;
        }
        if version < 6 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/006.sql"))?;
            tx.commit()?;
        }
        if version < 7 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/007.sql"))?;
            tx.commit()?;
        }
        if version < 8 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/008.sql"))?;
            tx.commit()?;
        }
        if version < 9 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/009.sql"))?;
            tx.commit()?;
        }
        if version < 10 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/010.sql"))?;
            super::purchases::backfill(&tx)?;
            tx.commit()?;
        }
        if version < 11 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/011.sql"))?;
            tx.commit()?;
        }
        if version < 12 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/012.sql"))?;
            tx.commit()?;
        }
        if version < 13 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/013.sql"))?;
            tx.commit()?;
        }
        if version < 14 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/014.sql"))?;
            tx.commit()?;
        }
        // Workers live in the parent desktop process, never across application restarts.
        db.execute("UPDATE chats SET phase='error' WHERE phase='working'", [])?;
        Ok(Self(db))
    }
    fn exists(&self, profile: &str) -> Result<()> {
        ensure!(
            self.0.query_row(
                "SELECT EXISTS(SELECT 1 FROM profiles WHERE profile=?1)",
                [profile],
                |r| r.get::<_, bool>(0)
            )?,
            Fault::Missing
        );
        Ok(())
    }
}

impl Repository for Sqlite {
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
        const COLUMNS: &str = "json_object('phase',phase,'thread',thread,'agent',agent,'revision',revision,'task',task,'model',model,'options',json(options),'subject',subject,'updated_at',updated_at)";
        match operation {
            Operation::Overview => {
                let items = read_many(
                    &self.0,
                    &format!("SELECT {COLUMNS} FROM chats ORDER BY updated_at DESC,rowid DESC"),
                    [],
                )?;
                Ok(json!({"items":items}))
            }
            Operation::Finish { thread, phase } => {
                let n=self.0.execute("UPDATE chats SET phase=?2, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE thread=?1",params![thread,phase])?;
                ensure!(n == 1, super::bad("Чат не найден"));
                Ok(json!({}))
            }
            Operation::List { task, offset } => {
                let items = read_many(
                    &self.0,
                    &format!(
                        "SELECT {COLUMNS} FROM chats WHERE ?1 IS NULL OR task=?1 ORDER BY updated_at DESC,rowid DESC LIMIT 101 OFFSET ?2"
                    ),
                    params![task, offset],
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
                let mut rows=read_many(&self.0,"SELECT json_object('seq',seq,'role',role,'text',message,'created_at',created_at)
                    FROM chat_messages WHERE thread=?1 AND (?2 IS NULL OR seq<?2) ORDER BY seq DESC LIMIT 51",params![thread,before])?;
                chat["more"] = json!(rows.len() > 50);
                rows.truncate(50);
                rows.reverse();
                chat["messages"] = json!(rows);
                Ok(chat)
            }
            Operation::Start {
                thread,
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
                tx.execute(
                    "INSERT INTO chat_messages(thread,role,message) VALUES(?1,'user',?2)",
                    params![thread, message],
                )?;
                tx.commit()?;
                Ok(json!({"thread":thread}))
            }
            Operation::Append {
                thread,
                role,
                message,
            } => {
                let tx = self
                    .0
                    .transaction_with_behavior(TransactionBehavior::Immediate)?;
                let count=tx.execute("UPDATE chats SET phase=CASE WHEN ?2='user' THEN 'working' ELSE phase END, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE thread=?1",params![thread,role])?;
                ensure!(count == 1, super::bad("Чат не найден"));
                tx.execute(
                    "INSERT INTO chat_messages(thread,role,message) VALUES(?1,?2,?3)",
                    params![thread, role, message],
                )?;
                tx.commit()?;
                Ok(json!({"thread":thread}))
            }
        }
    }

    fn feed(&mut self, op: &str, data: Value) -> Result<Value> {
        radar::feed(&self.0, op, data)
    }
    fn research(&mut self, op: &str, data: Value) -> Result<Value> {
        radar::research(&mut self.0, op, data)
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
            json!({"card":card,"runs":runs,"documents":documents["items"],"documents_next_offset":documents["next_offset"]}),
        )
    }
    fn save_run(&mut self, task: i64, body: Value) -> Result<Value> {
        self.0.execute(
            "INSERT INTO agent_runs(task,body) VALUES(?1,?2)",
            params![task, serde_json::to_string(&body)?],
        )?;
        Ok(json!({"run":self.0.last_insert_rowid()}))
    }
    fn profiles(&self, offset: u32) -> Result<Value> {
        let entries = read_many(
            &self.0,
            "SELECT json_object('profile',profile,'name',json_extract(body,'$.name'),'revision',revision) FROM profiles ORDER BY profile LIMIT 101 OFFSET ?1",
            [offset],
        )?;
        Ok(page(entries, offset))
    }
    fn profile(&self, key: &str) -> Result<Value> {
        let s = self
            .0
            .query_row("SELECT body FROM profiles WHERE profile=?1", [key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .ok_or(Fault::Missing)?;
        Ok(serde_json::from_str(&s)?)
    }
    fn save_profile(&mut self, mut p: Supplier) -> Result<Value> {
        let old = p.revision;
        p.revision = old.checked_add(1).ok_or(Fault::Conflict)?;
        let body = serde_json::to_string(&p)?;
        let n = if old == 0 {
            self.0.execute("INSERT INTO profiles(profile,revision,body) VALUES(?1,1,?2) ON CONFLICT(profile) DO NOTHING",params![p.profile,body])?
        } else {
            self.0.execute(
                "UPDATE profiles SET revision=?1,body=?2 WHERE profile=?3 AND revision=?4",
                params![p.revision, body, p.profile, old],
            )?
        };
        ensure!(n == 1, Fault::Conflict);
        Ok(json!(p))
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
        Ok(json!({"items":items}))
    }
    fn save_card(&mut self, mut c: Card) -> Result<Value> {
        self.exists(&c.profile)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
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
        super::purchases::record(&tx, &c.profile, &c.id, &c.url)?;
        tx.commit()?;
        Ok(json!(c))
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
        let size = i64::try_from(file.size())?;
        let (content, storage_key) = match file {
            super::documents::DocumentData::Inline(bytes) => (Some(bytes), None),
            super::documents::DocumentData::Disk { key, .. } => (None, Some(key)),
        };
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_document_link(&tx, meta.profile.as_deref(), meta.id.as_deref())?;
        tx.execute("INSERT INTO contract_documents(profile,purchase,filename,kind,content,storage_key,size_bytes)
            VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![meta.profile, meta.id, meta.filename, json!(meta.kind).as_str(),content,storage_key,size])?;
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
        let row = self
            .0
            .query_row(
                "SELECT filename,content,storage_key,size_bytes FROM contract_documents
             WHERE document=?1 AND (?2 IS NULL OR (profile=?2 AND purchase=?3))",
                params![
                    document,
                    key.as_ref().map(|k| &k.profile),
                    key.as_ref().map(|k| &k.id)
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<Vec<u8>>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()?
            .ok_or(Fault::MissingDocument)?;
        let (filename, content, storage_key, size) = row;
        let file = if let Some(key) = storage_key {
            super::documents::DocumentData::Disk {
                key,
                size: u64::try_from(size)?,
            }
        } else {
            super::documents::DocumentData::Inline(content.context("Нет содержимого документа")?)
        };
        Ok((filename, file))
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
