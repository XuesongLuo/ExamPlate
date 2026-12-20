-- Preserve existing snapshots, including drafts created before version checks.
ALTER TABLE questions ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE exams ADD COLUMN plan_revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE exams ADD COLUMN cancelled_at INTEGER CHECK(cancelled_at IS NULL OR status='draft');
CREATE INDEX exam_paper ON exams(paper_id);
