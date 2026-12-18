-- Drafts point to immutable paper snapshots. Published items use the same positional IDs.
CREATE VIEW judge_questions AS
 SELECT exam_id,item_id,position,private_json FROM exam_items
 WHERE kind='编程' AND json_type(private_json,'$.coding')='object'
 UNION ALL
 SELECT e.id,printf('Q%02d',q.key+1),q.key,q.value
 FROM exams e JOIN papers p ON p.id=e.paper_id JOIN json_each(p.questions) q
 WHERE e.status='draft' AND json_extract(q.value,'$.kind')='编程'
 AND json_type(q.value,'$.coding')='object';
CREATE TABLE judge_versions (
 id INTEGER PRIMARY KEY,
 exam_id INTEGER NOT NULL,
 item_id TEXT NOT NULL,
 config TEXT NOT NULL,
 verified INTEGER NOT NULL DEFAULT 0,
 paused INTEGER NOT NULL DEFAULT 0,
 created INTEGER NOT NULL DEFAULT(unixepoch()),
 FOREIGN KEY(exam_id) REFERENCES exams(id)
);
CREATE INDEX judge_item ON judge_versions(exam_id,item_id,id);
CREATE TABLE judge_jobs (
 id INTEGER PRIMARY KEY,
 version INTEGER NOT NULL REFERENCES judge_versions(id),
 attempt INTEGER REFERENCES receipts(attempt_id),
 digest TEXT NOT NULL,
 round INTEGER NOT NULL DEFAULT 1,
 token TEXT UNIQUE,
 state TEXT NOT NULL DEFAULT '排队中',
 details TEXT NOT NULL DEFAULT '[]',
 scores TEXT,
 created INTEGER NOT NULL DEFAULT(unixepoch()),
 updated INTEGER NOT NULL DEFAULT(unixepoch())
);
CREATE UNIQUE INDEX judge_unique ON judge_jobs(version,ifnull(attempt,0),digest,round);
CREATE INDEX judge_lookup ON judge_jobs(attempt,version,id);
CREATE VIEW judge_latest AS
 SELECT j.*,v.exam_id,v.item_id FROM judge_jobs j JOIN judge_versions v ON v.id=j.version
 WHERE v.id=(SELECT max(id) FROM judge_versions WHERE exam_id=v.exam_id AND item_id=v.item_id)
 AND j.id=(SELECT max(id) FROM judge_jobs WHERE version=v.id AND attempt IS j.attempt);
