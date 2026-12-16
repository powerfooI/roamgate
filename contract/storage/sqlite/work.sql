-- The statements the server runs on this database (crates/roamgate-work,
-- db.rs, through roamgate-base's SqliteDb::open), whitespace collapsed,
-- ? where the code puts a value.

-- module: crates/roamgate-work/src/db.rs
PRAGMA busy_timeout = 5000;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;
BEGIN IMMEDIATE; CREATE TABLE projects ( id TEXT PRIMARY KEY, seq INTEGER NOT NULL, data TEXT NOT NULL ) STRICT; CREATE TABLE items ( id TEXT PRIMARY KEY, seq INTEGER NOT NULL, project TEXT NOT NULL, data TEXT NOT NULL, rank TEXT ) STRICT; CREATE INDEX items_seq ON items(seq); CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT; PRAGMA user_version = 1; COMMIT;
SELECT COUNT(*) FROM pragma_table_info('items') WHERE name = 'rank';
ALTER TABLE items ADD COLUMN rank TEXT;
SELECT data FROM projects ORDER BY seq;
SELECT data, rank FROM items ORDER BY seq;
SELECT data FROM items ORDER BY seq;
SELECT value FROM meta WHERE key = ?;
INSERT INTO projects (id, seq, data) VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM projects), ?2) ON CONFLICT(id) DO UPDATE SET data = excluded.data;
INSERT INTO items (id, seq, project, data, rank) VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM items), ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET project = excluded.project, data = excluded.data, rank = excluded.rank;
UPDATE items SET rank = ? WHERE id = ?;
DELETE FROM items WHERE id = ?;
INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value;
