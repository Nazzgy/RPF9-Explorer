//! Check loose vehicle resources without opening a game directory or changing an archive.
use anyhow::{Context, Result, ensure};
use std::{env, path::PathBuf};

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let folder = PathBuf::from(args.next().context("Expected a folder and a vehicle ID")?);
    let stem = args
        .next()
        .and_then(|s| s.into_string().ok())
        .context("Expected a vehicle ID")?;
    ensure!(args.next().is_none(), "Expected a folder and a vehicle ID");
    let report = rpf9_explorer::vehicle_check::check(&folder, &stem)?;
    println!("Vehicle {stem}");
    for (level, count) in ["High", "Mid", "Low", "Base"].iter().zip(report.triangles) {
        println!("  {level:<6} {count:>8} triangles");
    }
    println!("Body and pickup batch LODs  {:?}", report.batches);
    println!("Handling modes  {}", report.handling_modes);
    for message in &report.diagnostics {
        println!("{message}");
    }
    println!("Offline inspection only. Game registration and runtime behaviour remain unverified.");
    ensure!(
        report
            .diagnostics
            .iter()
            .all(|s| !s.starts_with("INCOMPLETE")),
        "Incomplete vehicle package"
    );
    Ok(())
}
