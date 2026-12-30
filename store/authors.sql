-- Keep attribution outside editable card and journal payloads. Older revisions
-- have no matching row. Deleting a history also removes its attributions.
CREATE TABLE IF NOT EXISTS card_authors (
    profile TEXT NOT NULL, purchase TEXT NOT NULL, revision INTEGER NOT NULL,
    actor TEXT NOT NULL CHECK(json_valid(actor)),
    PRIMARY KEY(profile,purchase,revision),
    FOREIGN KEY(profile,purchase,revision) REFERENCES cards ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS research_authors (
    profile TEXT NOT NULL, purchase TEXT NOT NULL, revision INTEGER NOT NULL,
    actor TEXT NOT NULL CHECK(json_valid(actor)),
    PRIMARY KEY(profile,purchase,revision),
    FOREIGN KEY(profile,purchase,revision) REFERENCES research ON DELETE CASCADE
);

-- Chat history is independent of the tender archive. A continuation links to
-- its predecessor without copying, rewriting or re-attributing any messages.
CREATE TABLE IF NOT EXISTS archived_chats (
    thread TEXT PRIMARY KEY REFERENCES chats(thread) ON DELETE CASCADE,
    archived_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    successor TEXT UNIQUE REFERENCES chats(thread) ON DELETE SET NULL,
    partial_history INTEGER NOT NULL DEFAULT 0,
    CHECK (successor IS NULL OR successor != thread)
);

-- A specialist speaks in the lead's existing conversation.
CREATE TABLE IF NOT EXISTS chat_speakers (
    seq INTEGER PRIMARY KEY REFERENCES chat_messages(seq) ON DELETE CASCADE,
    agent TEXT NOT NULL
);

-- One store connection, held exclusively for the duration of a request.
-- Only the active desktop turn knows its reference. Never persist it.
CREATE TEMP TABLE chat_writers (thread TEXT PRIMARY KEY, writer TEXT NOT NULL UNIQUE);
CREATE TEMP TRIGGER forget_writer AFTER UPDATE OF phase ON main.chats
WHEN NEW.phase!='working' BEGIN
    DELETE FROM chat_writers WHERE thread=NEW.thread;
END;
CREATE TEMP TRIGGER delete_writer AFTER DELETE ON main.chats BEGIN
    DELETE FROM chat_writers WHERE thread=OLD.thread;
END;
CREATE TEMP TABLE request_author (actor TEXT);
INSERT INTO request_author VALUES(NULL);
CREATE TEMP TRIGGER card_author AFTER INSERT ON main.cards BEGIN
    INSERT INTO card_authors
        SELECT NEW.profile,NEW.purchase,NEW.revision,actor FROM request_author WHERE actor IS NOT NULL;
END;
CREATE TEMP TRIGGER research_author AFTER INSERT ON main.research BEGIN
    INSERT INTO research_authors
        SELECT NEW.profile,NEW.purchase,NEW.revision,actor FROM request_author WHERE actor IS NOT NULL;
END;

-- A later edit to price or title must not take credit for the last decision.
CREATE TEMP VIEW card_changes AS
SELECT c.profile,c.purchase,c.revision,c.stage,p.stage AS previous_stage,
       json_object('revision',c.revision,'recorded_at',c.recorded_at,'stage',c.stage,
                   'previous_stage',p.stage,'actor',json(a.actor)) AS change
FROM cards c
LEFT JOIN cards p ON p.profile=c.profile AND p.purchase=c.purchase AND p.revision=c.revision-1
LEFT JOIN card_authors a ON a.profile=c.profile AND a.purchase=c.purchase AND a.revision=c.revision;
