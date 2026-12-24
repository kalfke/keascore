-- Events are JSON documents. The server keeps the current ones in memory.
CREATE TABLE events (
    id    TEXT PRIMARY KEY,
    start INTEGER NOT NULL,
    data  TEXT NOT NULL
) STRICT;
CREATE INDEX events_start ON events (start);

-- Things that happened in an event: a start, a goal, an end. Clients make notifications from them.
CREATE TABLE moments (
    seq      INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL,
    at       INTEGER NOT NULL,
    data     TEXT NOT NULL
) STRICT;

CREATE TABLE teams (
    id   TEXT PRIMARY KEY,
    data TEXT NOT NULL
) STRICT;

-- The teams, players and leagues that the user follows.
CREATE TABLE follows (
    id   TEXT PRIMARY KEY,
    data TEXT NOT NULL
) STRICT;

CREATE TABLE kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

-- What a second source says about an event.
CREATE TABLE checks (
    event_id TEXT NOT NULL,
    source   TEXT NOT NULL,
    at       INTEGER NOT NULL,
    ok       INTEGER NOT NULL,
    note     TEXT NOT NULL,
    PRIMARY KEY (event_id, source)
) STRICT;
