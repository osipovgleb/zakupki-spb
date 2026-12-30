ALTER TABLE notes RENAME TO old_notes;
CREATE TABLE notes (
    note INTEGER PRIMARY KEY AUTOINCREMENT,
    revision INTEGER NOT NULL,
    text TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('inbox','later','done')),
    reminder TEXT,
    private INTEGER NOT NULL CHECK(private IN (0,1)),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
INSERT INTO notes SELECT note,revision,text,state,reminder,private,updated_at FROM old_notes;
CREATE TABLE note_purchases (
    note INTEGER NOT NULL REFERENCES notes ON DELETE CASCADE,
    profile TEXT NOT NULL,
    purchase TEXT NOT NULL,
    PRIMARY KEY(note,profile,purchase)
);
INSERT INTO note_purchases SELECT note,profile,purchase FROM old_notes WHERE profile IS NOT NULL;
DROP TABLE old_notes;
CREATE INDEX note_purchases_by_card ON note_purchases(profile,purchase);

CREATE TABLE purchase_identities (
    profile TEXT NOT NULL REFERENCES profiles,
    purchase TEXT NOT NULL,
    source_key TEXT NOT NULL,
    PRIMARY KEY(profile,purchase)
);
CREATE INDEX purchases_by_source ON purchase_identities(source_key);
CREATE VIEW note_purchase_scope AS
    SELECT DISTINCT n.note,p.profile,p.purchase,p.source_key
    FROM note_purchases n JOIN purchase_identities i USING(profile,purchase)
    JOIN purchase_identities p USING(source_key);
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
PRAGMA user_version=10;
