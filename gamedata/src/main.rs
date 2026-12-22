//! Refreshes the bundled game tables (artifact sets, characters, weapons, materials).
//! Run after a game patch: `cargo run -p gamedata`, then rebuild the app.

use anyhow::{Context, Result};
use flate2::{Compression, write::GzEncoder};
use std::{fs::File, path::Path};

#[tokio::main]
async fn main() -> Result<()> {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/data/game_data.json.gz");
    let mut data = anime_game_data::AnimeGameData::new();
    data.update().await.context("downloading game tables")?;

    // Write next to the target first, so a failed run keeps the old file.
    let tmp = out.with_extension("tmp");
    let encoder = GzEncoder::new(File::create(&tmp)?, Compression::best());
    data.save_to_writer(encoder)?;
    std::fs::rename(&tmp, &out)?;
    println!("wrote {} ({} bytes)", out.display(), out.metadata()?.len());
    Ok(())
}
