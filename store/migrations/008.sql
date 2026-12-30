-- Public registry data is independent of supplier cards and their private files.
-- Text lives in snapshots. An unchanged check only advances checked_at.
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
-- Backfill the existing feed, including installations with only a first page.
INSERT OR IGNORE INTO registry_jobs(purchase,kind,published)
    SELECT json_extract(value,'$.id'),'detail',coalesce(json_extract(value,'$.published'),'')
    FROM feed,json_each(feed.payload,'$.rows');
INSERT OR IGNORE INTO registry_jobs(purchase,kind,published,offer_count)
    SELECT json_extract(value,'$.id'),'offers',coalesce(json_extract(value,'$.published'),''),json_extract(value,'$.offer_count')
    FROM feed,json_each(feed.payload,'$.rows') WHERE json_extract(value,'$.offer_count')>0;
PRAGMA user_version=8;
