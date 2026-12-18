CREATE TABLE questions (
    code TEXT PRIMARY KEY,
    content TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE rosters (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    entries TEXT NOT NULL
);
CREATE TABLE papers (
    id INTEGER PRIMARY KEY,
    title TEXT NOT NULL,
    questions TEXT NOT NULL,
    total_cents INTEGER NOT NULL CHECK(total_cents > 0)
);
ALTER TABLE exams ADD COLUMN paper_id INTEGER REFERENCES papers(id);
ALTER TABLE exams ADD COLUMN classes TEXT;
ALTER TABLE exams ADD COLUMN minutes INTEGER;
ALTER TABLE exams ADD COLUMN roster_id INTEGER REFERENCES rosters(id);
CREATE TABLE exam_items (
    exam_id INTEGER NOT NULL REFERENCES exams(id),
    position INTEGER NOT NULL,
    item_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    points INTEGER NOT NULL,
    public_json TEXT NOT NULL,
    private_json TEXT NOT NULL,
    PRIMARY KEY(exam_id,item_id),
    UNIQUE(exam_id,position)
);
CREATE TABLE roster (
    exam_id INTEGER NOT NULL REFERENCES exams(id),
    student_no TEXT NOT NULL,
    class_name TEXT NOT NULL,
    name TEXT NOT NULL,
    PRIMARY KEY(exam_id,student_no)
);
