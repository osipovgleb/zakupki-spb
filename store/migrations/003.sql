-- Documents are immutable attachments of a purchase; Kanzo task IDs can change.
-- Keeping bytes and metadata together makes a completed upload and backups atomic.
CREATE TABLE contract_documents (
    document INTEGER PRIMARY KEY,
    profile TEXT NOT NULL REFERENCES profiles,
    purchase TEXT NOT NULL,
    filename TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('contract','annex','act','invoice','other')),
    content BLOB NOT NULL CHECK(length(content) BETWEEN 1 AND 20971520),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX documents_by_purchase ON contract_documents(profile,purchase,document);
PRAGMA user_version = 3;
