-- The global high score board (GET /api/v1/scores): the same best-first
-- ordering as the per-cave board, but across every cave.

CREATE INDEX scores_global_leaderboard ON scores (score DESC, submitted_at);