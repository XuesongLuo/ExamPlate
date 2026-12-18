CREATE TABLE receipts (
 attempt_id INTEGER PRIMARY KEY REFERENCES attempts(id),
 number TEXT NOT NULL UNIQUE,
 submitted INTEGER NOT NULL,
 method TEXT NOT NULL,
 revision INTEGER NOT NULL
);
CREATE TABLE snapshots (
 attempt_id INTEGER NOT NULL REFERENCES receipts(attempt_id),
 item_id TEXT NOT NULL,
 value TEXT NOT NULL,
 digest TEXT NOT NULL,
 PRIMARY KEY(attempt_id,item_id)
);
CREATE TABLE grades (
 attempt_id INTEGER NOT NULL,
 item_id TEXT NOT NULL,
 version INTEGER NOT NULL DEFAULT 0,
 status TEXT NOT NULL,
 scores TEXT NOT NULL,
 total INTEGER,
 comment TEXT NOT NULL DEFAULT '',
 notes TEXT NOT NULL DEFAULT '[]',
 PRIMARY KEY(attempt_id,item_id),
 FOREIGN KEY(attempt_id,item_id) REFERENCES snapshots(attempt_id,item_id)
);
CREATE TABLE audit_log (
 id INTEGER PRIMARY KEY, exam_id INTEGER NOT NULL REFERENCES exams(id),
 attempt_id INTEGER, item_id TEXT, action TEXT NOT NULL,
 details TEXT NOT NULL, created INTEGER NOT NULL DEFAULT(unixepoch())
);
ALTER TABLE answers ADD COLUMN answered INTEGER NOT NULL DEFAULT 0;
UPDATE answers SET answered=(value!='');
CREATE INDEX audit_exam ON audit_log(exam_id);
CREATE INDEX attempt_exam ON attempts(exam_id);
CREATE INDEX session_pending ON takeovers(attempt_id);

