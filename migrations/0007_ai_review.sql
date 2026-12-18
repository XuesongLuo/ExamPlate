-- Keep AI advice separate from both the deterministic result and the teacher's grade.
CREATE TABLE ai_reviews (
 job INTEGER PRIMARY KEY REFERENCES judge_jobs(id),
 model TEXT NOT NULL,
 advice TEXT NOT NULL,
 created INTEGER NOT NULL DEFAULT(unixepoch())
);
CREATE VIEW ai_candidates AS
 SELECT j.id,j.attempt,j.item_id,j.digest,j.details,j.scores,j.exam_id
 FROM judge_latest j JOIN grades g ON g.attempt_id=j.attempt AND g.item_id=j.item_id
 JOIN judge_versions v ON v.id=j.version
 WHERE j.state='已完成' AND g.status!='已确认' AND v.verified=1 AND v.paused=0
 AND NOT EXISTS(SELECT 1 FROM ai_reviews r WHERE r.job=j.id)
 AND EXISTS(SELECT 1 FROM json_each(v.config,'$.cases') c
   WHERE json_extract(c.value,'$.points')>0
   AND json_extract(j.details,'$['||c.key||'].status')!='通过');
