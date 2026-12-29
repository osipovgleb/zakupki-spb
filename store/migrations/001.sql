CREATE TABLE profiles (
  profile TEXT PRIMARY KEY,
  revision INTEGER NOT NULL,
  body TEXT NOT NULL CHECK(json_valid(body))
);
CREATE TABLE prices (
  profile TEXT NOT NULL REFERENCES profiles,
  sku TEXT NOT NULL,
  body TEXT NOT NULL CHECK(json_valid(body)),
  PRIMARY KEY(profile, sku)
);
CREATE TABLE feedback (
  seq INTEGER PRIMARY KEY,
  profile TEXT NOT NULL REFERENCES profiles,
  body TEXT NOT NULL CHECK(json_valid(body)),
  recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX feedback_by_profile ON feedback(profile,seq);
-- Public data is shared locally. Never store profile, keyword or private cost in these snapshots.
CREATE TABLE snapshots (
  seq INTEGER PRIMARY KEY,
  purchase TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('summary','detail','offers')),
  observed_at TEXT NOT NULL,
  body TEXT NOT NULL CHECK(json_valid(body))
);
CREATE INDEX snapshots_by_purchase ON snapshots(purchase,kind,seq);
-- An append-only revision journal. The board selects the latest revision of each card.
CREATE TABLE cards (
  profile TEXT NOT NULL REFERENCES profiles,
  purchase TEXT NOT NULL,
  revision INTEGER NOT NULL,
  stage TEXT NOT NULL,
  body TEXT NOT NULL CHECK(json_valid(body)),
  recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY(profile,purchase,revision)
);
PRAGMA user_version=1;
