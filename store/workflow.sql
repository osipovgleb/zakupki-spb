CREATE TABLE IF NOT EXISTS archived_tasks(task INTEGER NOT NULL, project TEXT NOT NULL, title TEXT NOT NULL, PRIMARY KEY(task,project));
CREATE TABLE IF NOT EXISTS archived_notes(note INTEGER PRIMARY KEY REFERENCES notes ON DELETE CASCADE);
-- The journal is authoritative. A feed exclusion may predate the first study.
CREATE VIEW IF NOT EXISTS tender_states AS
 SELECT i.source_key,r.profile,r.purchase,
        coalesce(json_extract(r.body,'$.workflow'),CASE c.stage
          WHEN 'skipped' THEN 'rejected' WHEN 'lost' THEN 'lost'
          WHEN 'completed' THEN 'completed' ELSE 'research' END) AS state
 FROM research r JOIN purchase_identities i USING(profile,purchase)
 JOIN cards c ON c.profile=r.profile AND c.purchase=r.purchase
   AND c.revision=(SELECT max(revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase)
 WHERE r.revision=(SELECT max(revision) FROM research n WHERE n.profile=r.profile AND n.purchase=r.purchase);

CREATE VIEW IF NOT EXISTS closed_tenders AS
 SELECT 'estore:' || purchase AS source_key FROM feed_exclusions
 UNION SELECT source_key FROM tender_states WHERE state IN
 ('archived','unviable','rejected','cancelled','expired','lost');

-- Earlier clients stored a refusal only on the tender card.
CREATE VIEW IF NOT EXISTS archived_feed AS
 SELECT purchase,body,rowid AS position FROM feed_exclusions
 UNION ALL
 SELECT substr(t.source_key,8),coalesce(
    (SELECT body FROM tender_cards d WHERE d.profile=t.profile AND d.purchase=t.purchase),
    (SELECT f.value FROM feed,json_each(feed.payload,'$.rows') f WHERE json_extract(f.value,'$.id')=substr(t.source_key,8)),
    json_object('id',substr(t.source_key,8),'number',substr(t.source_key,8),
                'title',json_extract(c.body,'$.title'),'detail_url',json_extract(c.body,'$.url'))),0
 FROM tender_states t JOIN cards c USING(profile,purchase)
 WHERE t.source_key LIKE 'estore:%' AND t.state IN ('rejected','lost')
 AND NOT EXISTS(SELECT 1 FROM feed_exclusions f WHERE f.purchase=substr(t.source_key,8))
 AND c.revision=(SELECT max(revision) FROM cards n WHERE n.profile=t.profile AND n.purchase=t.purchase)
 GROUP BY t.source_key;

-- A shared order stays open while any of its tenders is active.
CREATE VIEW IF NOT EXISTS closed_sources AS
 SELECT source_key FROM closed_tenders
 UNION SELECT p.source_key FROM purchase_primary p JOIN archived_tasks a USING(task) WHERE a.project='zakupki'
 UNION SELECT i.source_key FROM purchase_identities i JOIN cards c USING(profile,purchase) WHERE c.revision=(SELECT max(n.revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase) AND json_extract(c.body,'$.plan.status')='removed'
 UNION
 SELECT child.source_key FROM research_links l
 JOIN purchase_identities parent ON parent.profile=l.profile AND parent.purchase=l.purchase
 JOIN purchase_identities child ON child.profile=l.profile AND child.purchase=l.related
 JOIN cards c ON c.profile=l.profile AND c.purchase=l.related AND c.revision=(
   SELECT max(revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase)
 WHERE c.stage='planned'
 GROUP BY child.source_key
 HAVING min(parent.source_key IN (SELECT source_key FROM closed_tenders))=1;

CREATE VIEW IF NOT EXISTS cancelled_notes AS
 SELECT note FROM archived_notes
 UNION SELECT note FROM note_purchase_scope
 GROUP BY note HAVING min(source_key IN (SELECT source_key FROM closed_tenders)
 OR source_key IN (SELECT child.source_key FROM research_links l
 JOIN purchase_identities child ON child.profile=l.profile AND child.purchase=l.related
 JOIN purchase_identities parent ON parent.profile=l.profile AND parent.purchase=l.purchase
 GROUP BY child.source_key HAVING min(parent.source_key IN (SELECT source_key FROM closed_tenders))=1))=1
 UNION SELECT note FROM personal_tasks JOIN purchase_identities USING(profile,purchase) WHERE source_key IN (SELECT source_key FROM closed_tenders);

CREATE TABLE IF NOT EXISTS personal_tasks(
 note INTEGER PRIMARY KEY REFERENCES notes ON DELETE CASCADE,
 profile TEXT NOT NULL, purchase TEXT NOT NULL, task_key TEXT NOT NULL,
 priority TEXT NOT NULL, blocking INTEGER NOT NULL,
 UNIQUE(profile,purchase,task_key),
 FOREIGN KEY(profile,purchase) REFERENCES purchase_identities ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS task_context(
 note INTEGER PRIMARY KEY REFERENCES personal_tasks(note) ON DELETE CASCADE,
 reason TEXT, actor TEXT CHECK(actor IS NULL OR json_valid(actor))
);
CREATE TABLE IF NOT EXISTS tender_followups(
 profile TEXT NOT NULL, purchase TEXT NOT NULL, reason TEXT NOT NULL,
 serial INTEGER PRIMARY KEY AUTOINCREMENT, error TEXT,
 UNIQUE(profile,purchase),
 FOREIGN KEY(profile,purchase) REFERENCES purchase_identities ON DELETE CASCADE
);
CREATE TRIGGER IF NOT EXISTS personal_task_completed AFTER UPDATE OF state ON notes
 WHEN OLD.state!='done' AND NEW.state='done'
 BEGIN
 INSERT INTO tender_followups(profile,purchase,reason)
 SELECT profile,purchase,'answer' FROM personal_tasks p
 WHERE p.note=NEW.note AND blocking=1
 AND EXISTS(SELECT 1 FROM note_purchases l WHERE l.note=p.note AND l.purchase=p.purchase AND l.profile=p.profile)
 ON CONFLICT(profile,purchase) DO UPDATE SET reason=excluded.reason,serial=excluded.serial,error=NULL;
 END;

-- A manual move belongs to this version of the study. The next journal
-- entry or transfer resumes automatic placement without changing the contract.
CREATE TABLE IF NOT EXISTS research_columns(
 profile TEXT NOT NULL,purchase TEXT NOT NULL,revision INTEGER NOT NULL,
 column_id TEXT NOT NULL CHECK(column_id IN ('todo','doing','review','transferred','done')),
 PRIMARY KEY(profile,purchase),
 FOREIGN KEY(profile,purchase,revision) REFERENCES research(profile,purchase,revision) ON DELETE CASCADE
);
CREATE TRIGGER IF NOT EXISTS study_transfer_column AFTER INSERT ON research_transfers
 BEGIN
 DELETE FROM research_columns WHERE (profile,purchase) IN
   (SELECT profile,purchase FROM purchase_identities WHERE source_key=NEW.source_key);
 END;
CREATE TRIGGER IF NOT EXISTS study_return_column AFTER DELETE ON research_transfers
 BEGIN
 DELETE FROM research_columns WHERE (profile,purchase) IN
   (SELECT profile,purchase FROM purchase_identities WHERE source_key=OLD.source_key);
 END;

-- An event follows the journal revision that was current when it happened.
-- Keep the note and chat text in their own tables. No second copy of a conversation.
CREATE TABLE IF NOT EXISTS tender_events(
 seq INTEGER PRIMARY KEY,
 profile TEXT NOT NULL, purchase TEXT NOT NULL, revision INTEGER NOT NULL,
 kind TEXT NOT NULL, detail TEXT, note INTEGER,
 recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
 FOREIGN KEY(profile,purchase,revision) REFERENCES research ON DELETE CASCADE,
 FOREIGN KEY(note) REFERENCES notes ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS tender_events_by_purchase ON tender_events(profile,purchase,seq);
CREATE VIEW IF NOT EXISTS current_study AS
 SELECT profile,purchase,max(revision) AS revision FROM research GROUP BY profile,purchase;

CREATE TRIGGER IF NOT EXISTS trace_task AFTER INSERT ON personal_tasks BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,note)
 SELECT profile,purchase,revision,CASE WHEN NEW.blocking THEN 'question' ELSE 'task' END,NEW.note
 FROM current_study WHERE profile=NEW.profile AND purchase=NEW.purchase;
 DELETE FROM research_columns WHERE NEW.blocking AND profile=NEW.profile AND purchase=NEW.purchase;
END;
CREATE TRIGGER IF NOT EXISTS trace_answer AFTER UPDATE OF state ON notes
 WHEN OLD.state<>NEW.state AND NEW.state='done' BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,note)
 SELECT p.profile,p.purchase,r.revision,'answer',NEW.note
 FROM personal_tasks p JOIN current_study r USING(profile,purchase) WHERE p.note=NEW.note;
END;
CREATE TRIGGER IF NOT EXISTS trace_job_error AFTER UPDATE OF error ON tender_followups
 WHEN NEW.error IS NOT NULL BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,detail)
 SELECT profile,purchase,revision,'error',NEW.error FROM current_study
 WHERE profile=NEW.profile AND purchase=NEW.purchase;
END;
CREATE TRIGGER IF NOT EXISTS trace_agent_start AFTER INSERT ON chats WHEN NEW.task IS NOT NULL BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,detail)
 SELECT profile,purchase,revision,CASE WHEN error IS NOT NULL THEN 'working' WHEN reason='answer' THEN 'answer_start'
   WHEN reason='package' THEN 'package_start' ELSE 'working' END,NEW.agent
 FROM kanzo_links JOIN current_study USING(profile,purchase)
 LEFT JOIN tender_followups USING(profile,purchase) WHERE task=NEW.task;
 DELETE FROM tender_followups WHERE error IS NOT NULL AND (profile,purchase) IN
   (SELECT profile,purchase FROM kanzo_links WHERE task=NEW.task);
END;
CREATE TRIGGER IF NOT EXISTS trace_agent_phase AFTER UPDATE OF phase ON chats
 WHEN NEW.task IS NOT NULL AND NEW.phase IS NOT OLD.phase BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,detail)
 SELECT profile,purchase,revision,'chat_'||NEW.phase,NEW.agent
 FROM kanzo_links JOIN current_study USING(profile,purchase) WHERE task=NEW.task AND NEW.phase IS NOT NULL;
END;
CREATE TRIGGER IF NOT EXISTS trace_transfer AFTER INSERT ON research_transfers BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,detail)
 SELECT profile,purchase,revision,'transfer',NEW.project FROM purchase_identities
 JOIN current_study USING(profile,purchase) WHERE source_key=NEW.source_key;
END;
CREATE TRIGGER IF NOT EXISTS trace_column AFTER INSERT ON research_columns BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,detail)
 VALUES(NEW.profile,NEW.purchase,NEW.revision,'move',NEW.column_id);
END;
CREATE TRIGGER IF NOT EXISTS trace_column_update AFTER UPDATE ON research_columns
 WHEN OLD.column_id<>NEW.column_id OR OLD.revision<>NEW.revision BEGIN
 INSERT INTO tender_events(profile,purchase,revision,kind,detail)
 VALUES(NEW.profile,NEW.purchase,NEW.revision,'move',NEW.column_id);
END;
