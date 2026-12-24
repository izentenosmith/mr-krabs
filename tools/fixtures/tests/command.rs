//! The command that writes the files into a folder.

use std::path::Path;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    let command = env!("CARGO_BIN_EXE_mrk-fixtures");
    Command::new(command).args(args).output().unwrap()
}

#[test]
fn writes_every_file_of_the_seed_into_the_folder() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("command");
    let _ = std::fs::remove_dir_all(&folder);
    let output = run(&[folder.to_str().unwrap(), "7"]);
    assert!(output.status.success(), "{output:?}");

    let catalogue = mrk_fixtures::catalogue(7);
    assert_eq!(
        std::fs::read_dir(&folder).unwrap().count(),
        catalogue.len(),
        "two files share a name"
    );
    let listing = String::from_utf8(output.stdout).unwrap();
    for fixture in catalogue {
        let written = std::fs::read(folder.join(&fixture.file_name)).unwrap();
        assert!(written == fixture.bytes(), "{}", fixture.name);
        assert!(listing.contains(&fixture.file_name));
    }
}

#[test]
fn refuses_a_seed_that_is_not_a_number() {
    let output = run(&["never-created", "siete"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(!Path::new("never-created").exists());
}
