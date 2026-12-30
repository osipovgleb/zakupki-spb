-- Roles are reusable templates. Each agent has its own snapshot and revision.
ALTER TABLE workspace_settings RENAME TO previous_settings;
CREATE TABLE workspace_settings (
    kind TEXT NOT NULL CHECK(kind IN ('role','view','agent')),
    name TEXT NOT NULL, revision INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    PRIMARY KEY(kind,name)
);
INSERT INTO workspace_settings SELECT kind,name,revision,
    CASE WHEN kind='role' THEN json_remove(body,'$.skills','$.knowledge','$.options','$.role') ELSE body END
    FROM previous_settings;
INSERT INTO workspace_settings SELECT 'agent',name,revision,body FROM previous_settings
    WHERE kind='role' AND json_type(body,'$.skills')='array';
DROP TABLE previous_settings;
ALTER TABLE chats ADD COLUMN options TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(options));
PRAGMA user_version=6;

-- The approved request is frozen. An edited agent cannot change a scheduled job.
CREATE TABLE agent_schedules (
    name TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    plan TEXT NOT NULL CHECK(json_valid(plan)),
    slot INTEGER NOT NULL DEFAULT (unixepoch()/60),
    last_run TEXT, thread TEXT REFERENCES chats(thread), error TEXT
);
