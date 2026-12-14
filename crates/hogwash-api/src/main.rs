//! The `hogwash-api` server binary.
//!
//! Configuration (all optional):
//!
//! - `HOGWASH_CAVES_DIR` — the cave catalog directory (default: the repo's
//!   `caves/`).
//! - `HOGWASH_DATABASE_URL` — the SQLite URL (default: `hogwash.db` next to
//!   this crate).
//! - `HOGWASH_BIND` — the listen address (default: `127.0.0.1:3000`).

use std::{env, path::PathBuf, process, str::FromStr as _, sync::Arc};

use hogwash_api::{catalog::CaveCatalog, db, router, AppState};
use sqlx::{sqlite::SqliteConnectOptions, sqlite::SqlitePoolOptions};

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("hogwash-api: {err}");
        process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Configuration.
    let caves_dir = env::var_os("HOGWASH_CAVES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../caves"));
    let database_url = env::var("HOGWASH_DATABASE_URL").unwrap_or_else(|_| {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("hogwash.db");
        format!("sqlite:{}", path.display())
    });
    let bind = env::var("HOGWASH_BIND").unwrap_or_else(|_| "127.0.0.1:3000".to_string());

    // Load the cave catalog; fail fast on a broken catalog.
    let catalog = CaveCatalog::load(&caves_dir)?;
    let cave_count: u32 = catalog.packs().iter().map(|pack| pack.cave_count).sum();
    eprintln!(
        "hogwash-api: loaded {cave_count} caves in {} packs from {}",
        catalog.packs().len(),
        caves_dir.display()
    );

    // Connect and migrate the leaderboard database. sqlx 0.9 no longer
    // creates the file by default, so ask for it explicitly.
    let options = SqliteConnectOptions::from_str(&database_url)?.create_if_missing(true);
    let db = SqlitePoolOptions::new().connect_with(options).await?;
    db::migrate(&db).await?;

    let state = AppState {
        catalog: Arc::new(catalog),
        db,
    };
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    eprintln!("hogwash-api: listening on http://{bind}");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.ok();
        })
        .await?;
    Ok(())
}
