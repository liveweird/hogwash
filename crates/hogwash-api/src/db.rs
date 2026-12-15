//! SQLite persistence for verified leaderboard scores.
//!
//! Queries are runtime (`sqlx::query`), not the compile-time macros: the API
//! needs no `DATABASE_URL` at build time, and the schema is small and stable.

use sqlx::{sqlite::SqlitePool, Row};

/// A persisted score row.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreRow {
    /// The score's UUID v4 id.
    pub id: String,
    /// The cave the run was played on.
    pub cave_id: String,
    /// The miner's name.
    pub player_name: String,
    /// The authoritative score.
    pub score: u32,
    /// Whether the miner reached the open exit (always `true`: only completed
    /// runs are persisted).
    pub completed: bool,
    /// Diamonds collected.
    pub gems_collected: u16,
    /// Logic ticks the run lasted.
    pub ticks_used: u32,
    /// Logic ticks remaining when the run ended.
    pub time_remaining_ticks: u32,
    /// When the score was persisted (RFC 3339).
    pub submitted_at: String,
}

/// Runs the embedded migrations against `pool`.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when a migration fails to apply.
pub async fn migrate(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

/// Persists a verified score.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when the row cannot be written.
pub async fn insert_score(pool: &SqlitePool, row: &ScoreRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO scores \
         (id, cave_id, player_name, score, completed, gems_collected, ticks_used, time_remaining_ticks, submitted_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&row.id)
    .bind(&row.cave_id)
    .bind(&row.player_name)
    .bind(i64::from(row.score))
    .bind(if row.completed { 1 } else { 0 })
    .bind(i64::from(row.gems_collected))
    .bind(i64::from(row.ticks_used))
    .bind(i64::from(row.time_remaining_ticks))
    .bind(&row.submitted_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// The top `limit` scores for a cave, best first (earliest submission breaks
/// ties).
///
/// # Errors
///
/// Returns [`sqlx::Error`] when the query fails.
pub async fn top_scores(
    pool: &SqlitePool,
    cave_id: &str,
    limit: i64,
) -> Result<Vec<ScoreRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, cave_id, player_name, score, completed, gems_collected, ticks_used, time_remaining_ticks, submitted_at \
         FROM scores WHERE cave_id = ? ORDER BY score DESC, submitted_at ASC LIMIT ?",
    )
    .bind(cave_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(score_from_row).collect())
}

/// The top `limit` scores across every cave, best first (earliest submission
/// breaks ties) — the global high score board.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when the query fails.
pub async fn top_scores_global(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<ScoreRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, cave_id, player_name, score, completed, gems_collected, ticks_used, time_remaining_ticks, submitted_at \
         FROM scores ORDER BY score DESC, submitted_at ASC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(score_from_row).collect())
}

/// Maps a query row onto a [`ScoreRow`].
fn score_from_row(row: &sqlx::sqlite::SqliteRow) -> ScoreRow {
    ScoreRow {
        id: row.get("id"),
        cave_id: row.get("cave_id"),
        player_name: row.get("player_name"),
        score: row.get::<i64, _>("score") as u32,
        completed: row.get::<i64, _>("completed") != 0,
        gems_collected: row.get::<i64, _>("gems_collected") as u16,
        ticks_used: row.get::<i64, _>("ticks_used") as u32,
        time_remaining_ticks: row.get::<i64, _>("time_remaining_ticks") as u32,
        submitted_at: row.get("submitted_at"),
    }
}
