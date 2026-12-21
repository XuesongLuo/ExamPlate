ALTER TABLE papers ADD COLUMN rules TEXT;
CREATE TABLE drawn_items (
    attempt_id INTEGER NOT NULL REFERENCES attempts(id),
    position INTEGER NOT NULL,
    item_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    public_json TEXT NOT NULL,
    private_json TEXT NOT NULL,
    PRIMARY KEY(attempt_id,item_id),
    UNIQUE(attempt_id,position)
);

CREATE VIEW student_items AS
SELECT a.id AS attempt_id,a.exam_id,i.position,i.item_id,i.kind,i.public_json,i.private_json
FROM attempts a JOIN exam_items i ON i.exam_id=a.exam_id
LEFT JOIN exams e ON e.id=a.exam_id LEFT JOIN papers p ON p.id=e.paper_id
WHERE p.rules IS NULL
UNION ALL
SELECT d.attempt_id,a.exam_id,d.position,d.item_id,d.kind,d.public_json,d.private_json
FROM drawn_items d JOIN attempts a ON a.id=d.attempt_id;

CREATE VIEW paper_sizes AS
SELECT id,COALESCE((SELECT sum(json_extract(value,'$.count')) FROM json_each(rules)),json_array_length(questions)) AS size FROM papers;
