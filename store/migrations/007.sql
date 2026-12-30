-- A built-in view, independent of editable projects and the legal contract stage.
-- Only explicit operator moves need their own rows.
CREATE TABLE work_state (
    item TEXT PRIMARY KEY NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('draft','working','question','ready','error','pass','auto')),
    revision INTEGER NOT NULL,
    changed TEXT NOT NULL
);
ALTER TABLE chats ADD COLUMN phase TEXT CHECK(phase IN ('working','question','ready','error'));
UPDATE chats SET phase='error' WHERE
    (SELECT role FROM chat_messages WHERE thread=chats.thread AND role!='event' ORDER BY seq DESC LIMIT 1)='error';
PRAGMA user_version=7;
