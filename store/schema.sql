-- Workspace and purchase history
CREATE TABLE workspaces (name TEXT PRIMARY KEY NOT NULL);
CREATE TABLE prices (
    profile TEXT NOT NULL REFERENCES workspaces,
    sku TEXT NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    PRIMARY KEY(profile, sku)
);
CREATE TABLE feedback (
    seq INTEGER PRIMARY KEY,
    profile TEXT NOT NULL REFERENCES workspaces,
    body TEXT NOT NULL CHECK(json_valid(body)),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX feedback_by_profile ON feedback(profile,seq);
CREATE TABLE cards (
    profile TEXT NOT NULL REFERENCES workspaces,
    purchase TEXT NOT NULL,
    revision INTEGER NOT NULL,
    stage TEXT NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(profile,purchase,revision)
);
CREATE TABLE kanzo_links (
    task INTEGER PRIMARY KEY CHECK(task > 0),
    profile TEXT NOT NULL REFERENCES workspaces,
    purchase TEXT NOT NULL,
    project TEXT NOT NULL,
    UNIQUE(profile,purchase,project)
);
CREATE TABLE purchase_identities (
    profile TEXT NOT NULL REFERENCES workspaces,
    purchase TEXT NOT NULL,
    source_key TEXT NOT NULL,
    PRIMARY KEY(profile,purchase)
);
CREATE INDEX purchases_by_source ON purchase_identities(source_key);
CREATE TABLE purchase_boards (
    source_key TEXT NOT NULL,
    project TEXT NOT NULL CHECK(project!='zakupki'),
    excluded INTEGER NOT NULL DEFAULT 0 CHECK(excluded IN (0,1)),
    PRIMARY KEY(source_key,project)
);
CREATE VIEW purchase_primary AS
    SELECT i.source_key,min(l.task) AS task
    FROM purchase_identities i JOIN kanzo_links l ON l.profile=i.profile AND l.purchase=i.purchase
    WHERE l.project='zakupki' GROUP BY i.source_key;
CREATE VIEW purchase_locations AS
    SELECT p.source_key,p.task,l.profile,l.purchase,'zakupki' AS project
    FROM purchase_primary p JOIN kanzo_links l USING(task)
    UNION ALL
    SELECT p.source_key,p.task,l.profile,l.purchase,b.project
    FROM purchase_primary p JOIN kanzo_links l USING(task) JOIN purchase_boards b USING(source_key)
    WHERE b.excluded=0;
CREATE TABLE contract_documents (
    document INTEGER PRIMARY KEY AUTOINCREMENT,
    profile TEXT REFERENCES workspaces,
    purchase TEXT,
    filename TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('contract','annex','act','invoice','other')),
    storage_key TEXT NOT NULL UNIQUE,
    size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 1 AND 1073741824),
    revision INTEGER NOT NULL DEFAULT 1,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    CHECK((profile IS NULL) = (purchase IS NULL))
);
CREATE INDEX documents_by_purchase ON contract_documents(profile,purchase,document);

-- Public registry snapshots and pending downloads
CREATE TABLE feed (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    minutes INTEGER NOT NULL DEFAULT 15,
    target INTEGER NOT NULL DEFAULT 20,
    revision INTEGER NOT NULL DEFAULT 0,
    attempted INTEGER NOT NULL DEFAULT 0,
    refreshed INTEGER NOT NULL DEFAULT 0,
    warning TEXT,
    payload TEXT
);
INSERT INTO feed(singleton) VALUES(1);
CREATE TABLE snapshots (
    seq INTEGER PRIMARY KEY,
    purchase TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('summary','detail','offers')),
    observed_at TEXT NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body))
);
CREATE INDEX snapshots_by_purchase ON snapshots(purchase,kind,seq);
CREATE TABLE registry_jobs (
    seq INTEGER PRIMARY KEY,
    purchase TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('detail','offers','file')),
    published TEXT NOT NULL DEFAULT '',
    remote_id TEXT NOT NULL DEFAULT '',
    version TEXT NOT NULL DEFAULT '',
    filename TEXT,
    offer_count INTEGER,
    checked_at TEXT,
    pending INTEGER NOT NULL DEFAULT 1,
    active INTEGER NOT NULL DEFAULT 1,
    retry_at INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    UNIQUE(purchase,kind,remote_id,version)
);
CREATE INDEX registry_pending ON registry_jobs(kind,published DESC)
    WHERE active=1 AND pending=1;
CREATE TABLE registry_files (
    job INTEGER PRIMARY KEY REFERENCES registry_jobs(seq),
    content BLOB NOT NULL CHECK(length(content) BETWEEN 1 AND 20971520)
);

-- Agents, chats and schedules
CREATE TABLE workspace_settings (
    kind TEXT NOT NULL CHECK(kind IN ('role','view','agent')),
    name TEXT NOT NULL, revision INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    PRIMARY KEY(kind,name)
);
CREATE TABLE agent_runs (
    seq INTEGER PRIMARY KEY,
    task INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX run_task ON agent_runs(task,seq);
CREATE TABLE chats (
    thread TEXT PRIMARY KEY NOT NULL,
    agent TEXT NOT NULL,
    revision INTEGER NOT NULL,
    task INTEGER,
    model TEXT NOT NULL,
    subject TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    options TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(options)),
    phase TEXT CHECK(phase IN ('working','question','ready','error'))
);
CREATE TABLE chat_messages (
    seq INTEGER PRIMARY KEY,
    thread TEXT NOT NULL REFERENCES chats(thread),
    role TEXT NOT NULL CHECK(role IN ('user','assistant','event','error')),
    message TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX messages_by_thread ON chat_messages(thread,seq);
CREATE INDEX chats_by_date ON chats(updated_at DESC);
CREATE TABLE agent_schedules (
    name TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    plan TEXT NOT NULL CHECK(json_valid(plan)),
    slot INTEGER NOT NULL DEFAULT (unixepoch()/60),
    last_run TEXT, thread TEXT REFERENCES chats(thread), error TEXT
);
CREATE TABLE work_state (
    item TEXT PRIMARY KEY NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('draft','working','question','ready','error','pass','auto')),
    revision INTEGER NOT NULL,
    changed TEXT NOT NULL
);

-- Knowledge, notes and research
CREATE TABLE knowledge_entries (
    knowledge INTEGER PRIMARY KEY AUTOINCREMENT,
    code TEXT NOT NULL UNIQUE COLLATE NOCASE,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE notes (
    note INTEGER PRIMARY KEY AUTOINCREMENT,
    revision INTEGER NOT NULL,
    text TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('inbox','later','done')),
    reminder TEXT,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    position INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX notes_by_column ON notes(state,position);
CREATE TABLE note_purchases (
    note INTEGER NOT NULL REFERENCES notes ON DELETE CASCADE,
    profile TEXT NOT NULL,
    purchase TEXT NOT NULL,
    PRIMARY KEY(note,profile,purchase)
);
CREATE INDEX note_purchases_by_card ON note_purchases(profile,purchase);
CREATE VIEW note_purchase_scope AS
    SELECT DISTINCT n.note,p.profile,p.purchase,p.source_key
    FROM note_purchases n JOIN purchase_identities i USING(profile,purchase)
    JOIN purchase_identities p USING(source_key);
CREATE TABLE research (
    profile TEXT NOT NULL REFERENCES workspaces,
    purchase TEXT NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(profile,purchase,revision)
);
CREATE TABLE research_replies (
    task INTEGER NOT NULL, comment INTEGER NOT NULL, profile TEXT NOT NULL,
    purchase TEXT NOT NULL, revision INTEGER NOT NULL,
    PRIMARY KEY(task,comment),
    FOREIGN KEY(profile,purchase,revision) REFERENCES research ON DELETE CASCADE
);
CREATE TABLE research_links (
    profile TEXT NOT NULL,
    purchase TEXT NOT NULL,
    related TEXT NOT NULL,
    PRIMARY KEY(profile,purchase,related),
    FOREIGN KEY(profile,purchase) REFERENCES purchase_identities(profile,purchase) ON DELETE CASCADE,
    FOREIGN KEY(profile,related) REFERENCES purchase_identities(profile,purchase) ON DELETE CASCADE,
    CHECK(purchase <> related)
);
