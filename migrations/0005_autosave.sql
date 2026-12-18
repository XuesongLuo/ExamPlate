CREATE TABLE save_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    seconds INTEGER NOT NULL CHECK (seconds IN (5,10,15,20,30))
);
INSERT INTO save_policy VALUES (1,5);
