CREATE TABLE exams (
    id INTEGER PRIMARY KEY,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    status TEXT NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft','scheduled','running','ended')),
    starts_at INTEGER,
    ends_at INTEGER,
    CHECK (status NOT IN ('running','ended') OR
        (starts_at IS NOT NULL AND ends_at IS NOT NULL AND ends_at > starts_at))
);

