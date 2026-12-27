//! Initializes an isolated SQLite test database using the application's
//! authoritative `Storage::open_file` schema creation and migration path.
//! Refuses to operate on the user's real default database path.

use std::path::PathBuf;
use zenkai_core::Storage;

fn main() -> anyhow::Result<()> {
    let raw = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("usage: init_db <isolated-db-path>"))?;
    let target = PathBuf::from(raw);
    anyhow::ensure!(
        !target.as_os_str().is_empty(),
        "database path must not be empty"
    );
    let default_db = Storage::default_db_path();
    let target_cmp = std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
    let default_cmp = std::fs::canonicalize(&default_db).unwrap_or(default_db);
    anyhow::ensure!(
        target_cmp != default_cmp,
        "refusing to initialize the user's default database path"
    );
    let storage = Storage::open_file(&target)?;
    anyhow::ensure!(
        storage.quick_check()?,
        "initialized database failed quick_check"
    );
    println!("initialized {}", target.display());
    Ok(())
}
