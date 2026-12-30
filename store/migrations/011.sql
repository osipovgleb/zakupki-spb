ALTER TABLE notes ADD COLUMN position INTEGER NOT NULL DEFAULT 0;

WITH ordered AS MATERIALIZED (
    SELECT note, row_number() OVER (
        PARTITION BY state
        ORDER BY CASE WHEN state='later' THEN coalesce(reminder,'9999') END,
                 updated_at DESC, note DESC
    ) AS position
    FROM notes
)
UPDATE notes SET position=(SELECT ordered.position FROM ordered WHERE ordered.note=notes.note);

CREATE INDEX notes_by_column ON notes(state,position);
PRAGMA user_version=11;
