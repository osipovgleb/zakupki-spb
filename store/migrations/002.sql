-- The Kanzo database is private to Kanzo. Only store stable IDs here.
CREATE TABLE kanzo_links (
    task INTEGER PRIMARY KEY CHECK(task > 0),
    profile TEXT NOT NULL REFERENCES profiles,
    purchase TEXT NOT NULL,
    UNIQUE(profile,purchase)
);
CREATE TABLE workspace_settings (
    kind TEXT NOT NULL CHECK(kind IN ('role','view')),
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
PRAGMA user_version = 2;
