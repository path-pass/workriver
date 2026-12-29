CREATE TABLE action(id TEXT NOT NULL, generation INTEGER NOT NULL,
    kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL,
    outcome TEXT, seq INTEGER, at TEXT NOT NULL, PRIMARY KEY(id, generation));
CREATE TABLE beside(id TEXT NOT NULL PRIMARY KEY,
    agent TEXT, boot TEXT, deadline INTEGER,
    may_have_run INTEGER NOT NULL DEFAULT 0, launch_outcome TEXT);
CREATE TABLE command(
    seq INTEGER PRIMARY KEY, mark TEXT NOT NULL, agent_id TEXT NOT NULL, generation INTEGER NOT NULL,
    operation TEXT NOT NULL, method TEXT NOT NULL, path TEXT NOT NULL, content_type TEXT,
    size INTEGER NOT NULL, filenames TEXT NOT NULL, body BLOB, outcome TEXT);
CREATE TABLE identity(id);
CREATE TABLE stored(id TEXT NOT NULL PRIMARY KEY);
CREATE UNIQUE INDEX action_id ON action(id);
CREATE INDEX command_agent ON command(agent_id, seq);
CREATE INDEX command_pending ON command(seq) WHERE outcome IS NULL;
