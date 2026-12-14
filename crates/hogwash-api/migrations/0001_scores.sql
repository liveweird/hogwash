-- Verified leaderboard scores (Phase 3).
--
-- Only *completed* runs are ever persisted (contracts/openapi.yaml:
-- POST /api/v1/scores persists completions only), so `completed` is always 1
-- here; the column keeps each row self-describing.

CREATE TABLE scores (
    id                   TEXT    PRIMARY KEY NOT NULL, -- UUID v4
    cave_id              TEXT    NOT NULL,
    player_name          TEXT    NOT NULL,
    score                INTEGER NOT NULL,
    completed            INTEGER NOT NULL,             -- 0/1; always 1
    gems_collected       INTEGER NOT NULL,
    ticks_used           INTEGER NOT NULL,
    time_remaining_ticks INTEGER NOT NULL,
    submitted_at         TEXT    NOT NULL               -- RFC 3339 (UTC)
);

-- Leaderboard reads: top scores per cave, earliest submission breaks ties.
CREATE INDEX scores_cave_leaderboard ON scores (cave_id, score DESC, submitted_at);