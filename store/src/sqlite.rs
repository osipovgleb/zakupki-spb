//! SQLite-specific SQL lives here and in migrations/, never in MCP or registry.
use super::{Fault, Repository, Snapshot};
use anyhow::{Result, ensure};
use common::*;
use rusqlite::{Connection, OptionalExtension, Params, TransactionBehavior, params};
use serde_json::{Value, json};
use std::time::Duration;

pub struct Sqlite(Connection);

fn read_many(c: &Connection, sql: &str, params: impl Params) -> Result<Vec<Value>> {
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
            (0..=1).contains(&version),
            "Unsupported database version {version}"
        );
        if version == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("../migrations/001.sql"))?;
            tx.commit()?;
        }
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
        tx.commit()?;
        Ok(json!(c))
    }
}
