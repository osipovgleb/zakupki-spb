CREATE TABLE knowledge_entries (
    knowledge INTEGER PRIMARY KEY AUTOINCREMENT,
    code TEXT NOT NULL UNIQUE COLLATE NOCASE,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1
);
INSERT INTO knowledge_entries(code,title,description)
    SELECT 'interesy','Интересы',interests FROM knowledge WHERE trim(interests)!='';
INSERT INTO knowledge_entries(code,title,description)
    SELECT 'usloviya-proverki','Условия проверки',rules FROM knowledge WHERE trim(rules)!='';
DROP TABLE knowledge;
PRAGMA user_version=14;
