ALTER TABLE contract_documents RENAME TO old_contract_documents;
CREATE TABLE contract_documents (
    document INTEGER PRIMARY KEY AUTOINCREMENT,
    profile TEXT REFERENCES profiles,
    purchase TEXT,
    filename TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('contract','annex','act','invoice','other')),
    content BLOB,
    storage_key TEXT UNIQUE,
    size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 1 AND 1073741824),
    revision INTEGER NOT NULL DEFAULT 1,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    CHECK((profile IS NULL) = (purchase IS NULL)),
    CHECK((content IS NULL) != (storage_key IS NULL))
);
INSERT INTO contract_documents(document,profile,purchase,filename,kind,content,size_bytes,recorded_at)
    SELECT document,profile,purchase,filename,kind,content,length(content),recorded_at FROM old_contract_documents;
DROP TABLE old_contract_documents;
CREATE INDEX documents_by_purchase ON contract_documents(profile,purchase,document);
PRAGMA user_version=13;
