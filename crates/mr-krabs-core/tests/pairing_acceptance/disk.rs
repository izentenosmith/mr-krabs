//! REQ-804 on a Mac: a full disk, and what Time Machine says it leaves out (X-832).

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use mr_krabs_core::{Sealed, SealedFile};
use mrk_net::CANCELLED;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::air::{Air, ms, soon};
use crate::mac::*;
use crate::peer::*;

fn runs(program: &str, args: &[&str]) -> String {
    let mut command = Command::new(program);
    let done = command.args(args).stdin(Stdio::null()).output().unwrap();
    assert!(done.status.success(), "{program} {}", args[0]);
    String::from_utf8(done.stdout).unwrap()
}

/// A disk of 12 MB in a file, which no window shows.
struct Disk {
    dir: PathBuf,
}

impl Disk {
    fn new(test: &str) -> Self {
        let disk = Self {
            dir: folder(test, "disk"),
        };
        let (image, root) = (disk.dir.join("disk.dmg"), disk.root());
        fs::create_dir(&root).unwrap();
        let (image, root) = (image.to_str().unwrap(), root.to_str().unwrap());
        let made = ["create", "-quiet", "-size", "12m", "-fs", "APFS", image];
        runs("/usr/bin/hdiutil", &made);
        let mounted = ["attach", "-quiet", "-nobrowse", "-mountpoint", root, image];
        runs("/usr/bin/hdiutil", &mounted);
        disk
    }
    fn root(&self) -> PathBuf {
        self.dir.join("root")
    }
    /// Until not even a small file fits. The system frees a little more after each time, and a small
    /// one may fit where the big one can't grow, so those that fit stay.
    fn fill(&self) {
        let mut file = File::create(self.root().join("filler")).unwrap();
        for n in 0..1_000 {
            for size in [1 << 20, 1 << 12] {
                let block = vec![0; size];
                while file
                    .write_all(&block)
                    .and_then(|()| file.sync_all())
                    .is_ok()
                {}
            }
            let small = self.root().join(format!("small-{n}"));
            let written = File::create(&small).and_then(|mut small| {
                small.write_all(&[0; 20_000])?;
                small.sync_all()
            });
            if written.is_err() {
                let _ = fs::remove_file(&small);
                return;
            }
        }
        panic!("there is always space");
    }
    fn make_space(&self) {
        fs::remove_file(self.root().join("filler")).unwrap();
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let root = self.root();
        let mut command = Command::new("/usr/bin/hdiutil");
        let _ = command
            .args(["detach", "-quiet", "-force"])
            .arg(root)
            .status();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// It was cancelled on the other Mac, and can't be taken back from the database either.
#[test]
fn key07_on_a_full_disk_the_key_is_deleted_and_nobody_is_trusted_afterwards() {
    let air = Air::new();
    let disk = Disk::new("key07");
    let dir = disk.root().join("data");
    fs::create_dir(&dir).unwrap();
    let file = SealedFile::of_device_key(&dir);
    let mut new = Mac::with_chip_and(file, dir, "Mac Segundo", &air);
    let (host, pairing) = is_joined_by(&peer(7), &new, &air);
    new.ok("sync_join_confirm", json!({}));
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    assert!(new.key_file().exists());
    disk.fill();
    confirmed.refuse(CANCELLED);
    assert_eq!(new.at("ended")["why"], "cancelledThere");
    soon("the key's end", || !new.key_file().exists());
    disk.make_space();
    drop((pairing, host));

    new.reopen(|_| {});
    // Listed or not, as its database could be written or not.
    let is_read = |now: &Value| now["problem"] != "readingKey";
    let status = new.until("sync_status", "the end of reading", is_read);
    assert!(
        status == alone() || status["problem"] == "keyMissing",
        "{status}"
    );
    std::thread::sleep(ms(300));
    assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());
}

/// Whether Time Machine leaves it out.
fn is_excluded(path: &Path) -> bool {
    let said = runs("/usr/bin/tmutil", &["isexcluded", path.to_str().unwrap()]);
    assert!(said.starts_with('['), "tmutil says something else");
    said.starts_with("[Excluded]")
}

/// Whether it is by a mark of its own, wherever it is.
fn is_marked(path: &Path) -> bool {
    let marks = runs("/usr/bin/xattr", &[path.to_str().unwrap()]);
    marks.contains("com_apple_backup_excludeItem")
}

/// A folder that goes in the backups: the system's one for temporary files doesn't, and neither does
/// a `target` that cargo made.
struct BackedUp(PathBuf);

impl BackedUp {
    fn new() -> Self {
        let places = [env!("CARGO_TARGET_TMPDIR"), env!("CARGO_MANIFEST_DIR")];
        let name = format!("mrk-key08-{}", std::process::id());
        let made = places.map(|place| Self(Path::new(place).join(&name)));
        let found = made.into_iter().find(|one| {
            fs::create_dir_all(&one.0).unwrap();
            !is_excluded(&one.0)
        });
        found.expect("every place is left out whole, so nothing can be seen here")
    }
}

impl Drop for BackedUp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn key08_time_machine_leaves_out_the_folder_and_each_new_file() {
    let place = BackedUp::new();
    let data = &place.0;
    let beside = data.join("beside");
    fs::write(&beside, "in the backups").unwrap();
    let (file, path) = (SealedFile::of_device_key(data), key_file(data));
    // The last one is S1's.
    for sealer in [1, 1, 2] {
        file.replace(&Sealed::new(vec![sealer; 40]).unwrap())
            .unwrap();
        for one in [&path, path.parent().unwrap()] {
            assert!(is_excluded(one) && is_marked(one));
        }
        // Even out of its folder.
        let moved = data.join("moved");
        fs::rename(&path, &moved).unwrap();
        assert!(is_excluded(&moved));
    }
    assert!(!is_excluded(&beside) && !is_excluded(data));
}
