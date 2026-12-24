//! Writes every file of the catalogue into a folder, for trying the app by hand:
//! `cargo run -p mrk-fixtures -- target/scratch/fixtures [seed]`.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, seed) = match args.as_slice() {
        [folder] => (folder, Ok(1)),
        [folder, seed] => (folder, seed.parse()),
        _ => return usage(),
    };
    let Ok(seed) = seed else { return usage() };
    match write_all(Path::new(folder), seed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{folder}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("usage: mrk-fixtures <folder> [seed]");
    ExitCode::from(2)
}

fn write_all(folder: &Path, seed: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for fixture in mrk_fixtures::catalogue(seed) {
        fixture.write_to(folder)?;
        println!("{}: {}", fixture.file_name, fixture.purpose);
    }
    Ok(())
}
