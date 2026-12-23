-- Keep existing unconfirmed candidates. Also allow optional advice for a
-- partial automated grade only while the original machine grade is untouched.
WITH candidates AS (
 SELECT * FROM ai_candidates
 UNION ALL
 SELECT j.id,j.attempt,j.item_id,j.digest,j.details,j.scores,j.exam_id
 FROM judge_latest j
 JOIN grades g ON g.attempt_id=j.attempt AND g.item_id=j.item_id
 JOIN judge_versions v ON v.id=j.version
 WHERE j.state='已完成' AND v.verified=1 AND v.paused=0
 AND g.status='已确认' AND g.version=1 AND g.scores=j.scores
 AND EXISTS(SELECT 1 FROM audit_log l WHERE l.exam_id=j.exam_id AND l.attempt_id=j.attempt
   AND l.item_id=j.item_id AND l.action IN ('Hardhat 判分','输入输出判分') AND json_extract(l.details,'$.job')=j.id)
 AND NOT EXISTS(SELECT 1 FROM ai_reviews r WHERE r.job=j.id)
 AND EXISTS(SELECT 1 FROM json_each(j.details) d WHERE json_extract(d.value,'$.status')!='通过')
)
