-- The personal board and common knowledge live outside removable Kanzo projects.
CREATE TABLE knowledge (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    revision INTEGER NOT NULL DEFAULT 0,
    interests TEXT NOT NULL DEFAULT '',
    rules TEXT NOT NULL DEFAULT ''
);
INSERT INTO knowledge(singleton) VALUES(1);
CREATE TABLE notes (
    note INTEGER PRIMARY KEY AUTOINCREMENT,
    revision INTEGER NOT NULL,
    text TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('inbox','later','done')),
    reminder TEXT,
    private INTEGER NOT NULL CHECK(private IN (0,1)),
    profile TEXT, purchase TEXT,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    CHECK((profile IS NULL)=(purchase IS NULL))
);
CREATE INDEX notes_by_card ON notes(profile,purchase);
-- Keep no text in the digest. Acknowledging a window cannot consume later events.
CREATE TABLE changes_since_visit (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    profile TEXT, purchase TEXT, thread TEXT REFERENCES chats(thread) ON DELETE CASCADE,
    kind TEXT NOT NULL, recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TRIGGER journal_digest AFTER INSERT ON research
WHEN json_type(NEW.body,'$.comment') IS NULL
BEGIN
  INSERT INTO changes_since_visit(profile,purchase,kind)
    VALUES(NEW.profile,NEW.purchase,CASE WHEN NEW.revision=1 THEN 'found'
      WHEN json_extract(NEW.body,'$.phase')='ready' THEN 'ready' ELSE 'progress' END);
  INSERT INTO changes_since_visit(profile,purchase,kind)
    SELECT NEW.profile,NEW.purchase,'notes' WHERE json_array_length(NEW.body,'$.used_notes')>0;
END;
CREATE TRIGGER chat_digest AFTER UPDATE OF phase ON chats
WHEN NEW.phase IN ('ready','question','error') AND NEW.phase IS NOT OLD.phase
BEGIN
  INSERT INTO changes_since_visit(thread,kind) VALUES(NEW.thread,NEW.phase);
END;
CREATE TABLE research_replies (
    task INTEGER NOT NULL, comment INTEGER NOT NULL, profile TEXT NOT NULL,
    purchase TEXT NOT NULL, revision INTEGER NOT NULL,
    PRIMARY KEY(task,comment),
    FOREIGN KEY(profile,purchase,revision) REFERENCES research ON DELETE CASCADE
);
PRAGMA user_version=9;
