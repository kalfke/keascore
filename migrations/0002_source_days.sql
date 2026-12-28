-- The requests to each source on each day. It shows if a source refuses requests, also after a new start.
CREATE TABLE source_days (
    host     TEXT NOT NULL,
    day      TEXT NOT NULL,
    requests INTEGER NOT NULL DEFAULT 0,
    errors   INTEGER NOT NULL DEFAULT 0,
    refused  INTEGER NOT NULL DEFAULT 0,
    error    TEXT NOT NULL DEFAULT '',
    error_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (host, day)
) STRICT;
