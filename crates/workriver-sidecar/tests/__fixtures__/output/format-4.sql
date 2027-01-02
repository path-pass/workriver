CREATE TABLE entry(id TEXT PRIMARY KEY, kind TEXT NOT NULL, what TEXT,
    order_no INTEGER NOT NULL, no INTEGER NOT NULL, void INTEGER NOT NULL,
    state TEXT NOT NULL, result TEXT, reason TEXT, generation INTEGER, turn INTEGER,
    at TEXT NOT NULL);
CREATE TABLE event(seq INTEGER PRIMARY KEY AUTOINCREMENT,
    generation INTEGER NOT NULL, turn INTEGER NOT NULL,
    kind TEXT NOT NULL, at TEXT NOT NULL, raw_size INTEGER, body TEXT NOT NULL,
    raw TEXT);
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE sqlite_sequence(name,seq);
CREATE INDEX event_item ON event(iif(json_valid(body), json_extract(body, '$.item'), NULL), generation, seq) WHERE kind = 'tool';
CREATE INDEX event_kind ON event(kind, seq);
CREATE INDEX event_turn ON event(turn, seq);
