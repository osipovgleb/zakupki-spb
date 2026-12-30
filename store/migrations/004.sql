-- Chat transcripts survive context compaction. Credentials remain with Codex.
CREATE TABLE chats (
    thread TEXT PRIMARY KEY NOT NULL,
    agent TEXT NOT NULL,
    revision INTEGER NOT NULL,
    task INTEGER,
    model TEXT NOT NULL,
    subject TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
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
PRAGMA user_version = 4;
