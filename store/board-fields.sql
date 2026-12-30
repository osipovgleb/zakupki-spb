CREATE TABLE IF NOT EXISTS board_field_settings (
    board TEXT PRIMARY KEY CHECK(board IN ('research','notes','purchases')),
    revision INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body))
);
CREATE TABLE IF NOT EXISTS board_field_values (
    board TEXT NOT NULL CHECK(board IN ('research','notes','purchases')),
    record TEXT NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    PRIMARY KEY(board,record)
);
CREATE TRIGGER IF NOT EXISTS delete_note_field_values AFTER DELETE ON notes
BEGIN
    DELETE FROM board_field_values WHERE board='notes' AND record=CAST(OLD.note AS TEXT);
END;
CREATE TRIGGER IF NOT EXISTS delete_purchase_field_values AFTER DELETE ON cards
WHEN NOT EXISTS(SELECT 1 FROM cards WHERE purchase=OLD.purchase)
BEGIN
    DELETE FROM board_field_values WHERE board='purchases' AND record=OLD.purchase;
END;
CREATE TRIGGER IF NOT EXISTS delete_research_field_values AFTER DELETE ON research
WHEN NOT EXISTS(SELECT 1 FROM research WHERE purchase=OLD.purchase)
BEGIN
    DELETE FROM board_field_values WHERE board='research' AND record=OLD.purchase;
END;
