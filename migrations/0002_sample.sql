ALTER TABLE exams ADD COLUMN sample INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX one_sample ON exams(sample) WHERE sample=1 AND status='running';

CREATE TABLE attempts (
 id INTEGER PRIMARY KEY,
 exam_id INTEGER NOT NULL REFERENCES exams(id),
 student_no TEXT NOT NULL,
 class_name TEXT NOT NULL,
 name TEXT NOT NULL,
 revision INTEGER NOT NULL DEFAULT 0,
 current_item_id TEXT NOT NULL DEFAULT 'Q01',
 saved_at INTEGER,
 session_epoch INTEGER NOT NULL DEFAULT 1,
 session_hash TEXT UNIQUE NOT NULL,
 heartbeat INTEGER NOT NULL,
 UNIQUE(exam_id,student_no)
);
CREATE TABLE takeovers (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 attempt_id INTEGER NOT NULL REFERENCES attempts(id),
 session_hash TEXT UNIQUE NOT NULL,
 requested INTEGER NOT NULL
);
CREATE TABLE answers (
 attempt_id INTEGER NOT NULL REFERENCES attempts(id),
 item_id TEXT NOT NULL,
 value TEXT NOT NULL,
 flagged INTEGER NOT NULL,
 PRIMARY KEY(attempt_id,item_id)
);
CREATE TABLE mutations (
 attempt_id INTEGER NOT NULL REFERENCES attempts(id),
 request_id TEXT NOT NULL,
 digest TEXT NOT NULL,
 revision INTEGER NOT NULL,
 saved_at INTEGER NOT NULL,
 PRIMARY KEY(attempt_id,request_id)
);
