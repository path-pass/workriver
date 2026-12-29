CREATE TABLE meta(key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE output(
                agent_id TEXT NOT NULL, file TEXT NOT NULL, seq INTEGER NOT NULL, part INTEGER NOT NULL,
                generation INTEGER NOT NULL, turn INTEGER, kind TEXT, at TEXT, body TEXT, item TEXT,
                unreadable INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(agent_id, file, generation, seq, part));
CREATE TABLE output_file(
                agent_id TEXT NOT NULL, file TEXT NOT NULL, generation INTEGER NOT NULL, seq INTEGER NOT NULL,
                PRIMARY KEY(agent_id, file, generation));
CREATE INDEX output_item ON output(agent_id, file, generation, item, seq) WHERE item IS NOT NULL;
