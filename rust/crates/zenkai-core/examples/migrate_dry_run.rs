//! Read-only Electron user-data migration dry-run (Phase 8.4 acceptance tool).
//!
//! Runs the full migration pipeline in dry-run mode against an ISOLATED COPY
//! of an Electron userData directory and writes the exact machine-readable
//! report (source counts, destination counts, malformed/unsupported records)
//! to a JSON file. Never writes to the source profile; never touches a live
//! database.
//!
//! Usage: migrate_dry_run <isolated-userdata-copy> <out-report.json>
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let user_data = PathBuf::from(
        args.next()
            .ok_or_else(|| anyhow::anyhow!("usage: migrate_dry_run <userdata-copy> <out.json>"))?,
    );
    let out_path = PathBuf::from(
        args.next()
            .ok_or_else(|| anyhow::anyhow!("usage: migrate_dry_run <userdata-copy> <out.json>"))?,
    );

    // Destination is a throwaway in-memory-ish SQLite in the system temp dir.
    let dest_dir = std::env::temp_dir().join(format!(
        "zenkai_dryrun_dest_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    ));
    std::fs::create_dir_all(&dest_dir)?;
    let storage = zenkai_core::storage::Storage::open_file(&dest_dir.join("dryrun.db"))?;

    let report = zenkai_core::migration::import_electron_userdata_with_options(
        &user_data,
        None,
        &storage,
        zenkai_core::migration::MigrationOptions { dry_run: true },
    )?;

    let json = serde_json::to_string_pretty(&report)?;
    std::fs::write(&out_path, &json)?;
    println!("dry-run report written to {}", out_path.display());
    println!("{json}");

    let _ = std::fs::remove_dir_all(&dest_dir);
    Ok(())
}
