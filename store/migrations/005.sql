-- One task per project, one canonical purchase and one shared journal.
ALTER TABLE kanzo_links RENAME TO original_links;
CREATE TABLE kanzo_links (
    task INTEGER PRIMARY KEY CHECK(task > 0),
    profile TEXT NOT NULL REFERENCES profiles,
    purchase TEXT NOT NULL,
    project TEXT NOT NULL,
    UNIQUE(profile,purchase,project)
);
INSERT INTO kanzo_links SELECT task,profile,purchase,'zakupki' FROM original_links;
DROP TABLE original_links;
CREATE TABLE feed (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    minutes INTEGER NOT NULL DEFAULT 15,
    target INTEGER NOT NULL DEFAULT 20,
    rules TEXT NOT NULL DEFAULT '[]',
    revision INTEGER NOT NULL DEFAULT 0,
    attempted INTEGER NOT NULL DEFAULT 0,
    refreshed INTEGER NOT NULL DEFAULT 0,
    warning TEXT,
    payload TEXT
);
INSERT INTO feed(singleton) VALUES(1);
CREATE TABLE research (
    profile TEXT NOT NULL REFERENCES profiles,
    purchase TEXT NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(profile,purchase,revision)
);
PRAGMA user_version=5;
