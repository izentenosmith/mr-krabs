//! REQ-804: the file of a sealed key, by itself.

use std::fs::{self, File, Permissions};
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mr_krabs_core::{
    Backups, Chip, ChipError, ChipKeyStore, FakeChip, KeyStore, Purpose, Sealed, SealedFile,
    Secret, StoredKey,
};
use pretty_assertions::assert_eq;

/// The app's data folder of one test.
struct Data(PathBuf);

impl Data {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self) -> SealedFile {
        SealedFile::of_device_key(&self.0)
    }
    fn path(&self) -> PathBuf {
        crate::mac::key_file(&self.0)
    }
    fn folder(&self) -> PathBuf {
        self.0.join("not-backed-up")
    }
    /// Where a new one is written before it takes its place.
    fn new_path(&self) -> PathBuf {
        self.path().with_extension("new")
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.folder(), Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sealed(byte: u8, len: usize) -> Sealed {
    Sealed::new(vec![byte; len]).unwrap()
}

fn entry(n: u8) -> StoredKey {
    let mut bytes = [n; StoredKey::LEN];
    bytes[0] = 1;
    StoredKey::from_bytes(&bytes).unwrap()
}

fn opened(store: &ChipKeyStore) -> Option<Vec<u8>> {
    let entry = store.load().unwrap();
    entry.map(|entry| entry.as_bytes().to_vec())
}

#[test]
fn key05_each_save_has_a_new_key_of_the_chip_and_only_its_user_reads_the_file() {
    let data = Data::new("key05-new");
    let store = ChipKeyStore::new(Arc::new(FakeChip::default()), data.file());
    assert!(opened(&store).is_none());
    let mut before = Vec::<u8>::new();
    for _ in 0..3 {
        store.save(&entry(7)).unwrap();
        assert_eq!(opened(&store).unwrap(), entry(7).as_bytes());
        let now = fs::read(data.path()).unwrap();
        let is_in_both = |part: &[u8]| before.windows(8).any(|one| one == part);
        assert!(!now.windows(8).any(is_in_both), "sealed as before");
        before = now;
    }
    for (path, mode) in [(data.path(), 0o600), (data.folder(), 0o700)] {
        let found = fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(found & 0o777, mode);
    }
    assert!(!data.new_path().exists());
}

/// Whoever has the old one open goes on reading it whole: it isn't written over.
#[test]
fn key05_a_new_file_takes_the_place_of_the_old_one_at_once() {
    let data = Data::new("key05-whole");
    let (old, new) = (sealed(1, 3_000), sealed(2, 2_000));
    data.file().replace(&old).unwrap();
    let mut open = File::open(data.path()).unwrap();
    data.file().replace(&new).unwrap();
    let mut bytes = Vec::new();
    open.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, old.as_bytes());

    // And whoever reads while it is replaced finds one of the two.
    let file = data.file();
    thread::scope(|scope| {
        let writing = scope.spawn(|| {
            for n in 0..100 {
                file.replace([&old, &new][n % 2]).unwrap();
            }
        });
        while !writing.is_finished() {
            let found = data.file().read().unwrap().expect("there was none");
            assert!(found == old || found == new, "a part of one");
        }
    });
}

/// Fails at the last step before the new one takes its place, and sees the old one still there.
fn fails_late(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    assert_eq!(
        fs::read(path).unwrap(),
        b"",
        "written before it was excluded"
    );
    let live = path.with_extension("");
    assert_eq!(fs::read(live).unwrap(), [1; 40]);
    Err(ErrorKind::StorageFull.into())
}

#[test]
fn key05_a_write_that_fails_or_is_cut_leaves_the_file_of_before() {
    let data = Data::new("key05-cut");
    let (old, new) = (sealed(1, 40), sealed(2, 40));
    data.file().replace(&old).unwrap();
    let failing = data.file().excluding_with(fails_late);
    assert!(failing.replace(&new).is_err());
    assert_eq!(data.file().read().unwrap(), Some(old.clone()));
    assert!(!data.new_path().exists(), "it left what it had begun");

    // What a power cut leaves at each step: nothing, a part, all but the new name.
    for written in [0, 20, 40] {
        fs::write(data.new_path(), &new.as_bytes()[..written]).unwrap();
        assert_eq!(data.file().read().unwrap(), Some(old.clone()));
        data.file().replace(&new).unwrap();
        assert_eq!(data.file().read().unwrap(), Some(new.clone()));
        assert!(!data.new_path().exists());
        data.file().replace(&old).unwrap();
    }
}

#[test]
fn key06_deleting_leaves_nothing_to_open_and_can_be_repeated() {
    let data = Data::new("key06-gone");
    // Before the first key there isn't even a folder.
    data.file().delete().unwrap();
    assert!(!data.folder().exists());
    data.file().replace(&sealed(1, 40)).unwrap();
    // A whole one that never took its place is a key too.
    fs::write(data.new_path(), [2; 40]).unwrap();
    for _ in 0..2 {
        data.file().delete().unwrap();
        assert_eq!(fs::read_dir(data.folder()).unwrap().count(), 0);
        assert_eq!(data.file().read().unwrap(), None);
    }
}

#[test]
fn key06_a_file_that_cannot_be_removed_is_emptied_and_otherwise_it_is_an_error() {
    let data = Data::new("key06-empty");
    data.file().replace(&sealed(1, 40)).unwrap();
    fs::set_permissions(data.folder(), Permissions::from_mode(0o500)).unwrap();
    // Permissions don't stop root.
    let is_root = File::create(data.folder().join("probe")).is_ok();
    data.file().delete().unwrap();
    assert_eq!(data.path().exists(), !is_root);
    assert_eq!(data.file().read().unwrap(), None);
    fs::set_permissions(data.folder(), Permissions::from_mode(0o700)).unwrap();

    // Neither removed nor emptied.
    data.file().delete().unwrap();
    fs::create_dir_all(data.path().join("full")).unwrap();
    assert!(data.file().delete().is_err());
    fs::remove_dir_all(data.path()).unwrap();
    data.file().delete().unwrap();

    // The one before its place can't be deleted: the other goes all the same.
    data.file().replace(&sealed(1, 40)).unwrap();
    fs::create_dir_all(data.new_path().join("full")).unwrap();
    assert!(data.file().delete().is_err());
    assert!(!data.path().exists());
}

#[test]
fn key12_what_is_not_a_file_is_an_error_at_once() {
    let data = Data::new("key12-pipe");
    fs::create_dir_all(data.folder()).unwrap();
    let made = Command::new("mkfifo").arg(data.path()).status().unwrap();
    assert!(made.success());
    let (file, (done, answer)) = (data.file(), mpsc::channel());
    thread::spawn(move || done.send(file.read().is_err()));
    // Reading a pipe where nobody writes never ends.
    assert_eq!(answer.recv_timeout(Duration::from_secs(5)), Ok(true));
}

/// S1 seals the same key in another way, and puts it in the same file.
#[test]
fn key10_a_hand_over_cut_at_any_point_leaves_a_key_that_opens() {
    let data = Data::new("key10");
    let (old, new) = (FakeChip::default(), FakeChip::sealing_as(2));
    let key = b"the same key all the time";
    let seals = |by: &FakeChip| by.seal_for("device-key", key);
    let limit = Duration::from_secs(1);
    // Whoever opens it looks at the first byte to know who sealed it.
    let opens = || {
        let found = data.file().read().unwrap().expect("no file");
        let by = if found.sealer() == Sealed::BY_CHIP {
            &old
        } else {
            &new
        };
        let secret = by.open(Purpose::DeviceKey, &found, limit).unwrap();
        assert_eq!(secret.as_bytes(), key);
        found.sealer()
    };
    data.file().replace(&seals(&old)).unwrap();
    assert_eq!(opens(), 1);
    let handed = seals(&new);
    for written in 0..=handed.as_bytes().len() {
        fs::write(data.new_path(), &handed.as_bytes()[..written]).unwrap();
        assert_eq!(opens(), 1);
    }
    data.file().replace(&handed).unwrap();
    assert_eq!(opens(), 2);

    // An app from before says that it has no key, and leaves the file there.
    let found = data.file().read().unwrap().unwrap();
    let opened = old.open(Purpose::DeviceKey, &found, limit);
    assert_eq!(opened.err(), Some(ChipError::UnknownFormat));
    let store = ChipKeyStore::new(Arc::new(old), data.file());
    assert!(store.load().unwrap().is_none());
    assert_eq!(fs::read(data.path()).unwrap(), handed.as_bytes());
}

/// S1's key goes with the backups: it is of no use without its Mac, and the data none without it.
#[test]
fn key08_a_file_that_goes_with_the_backups_is_not_marked() {
    let data = Data::new("key08-in");
    let refuses = |_: &Path| Err(ErrorKind::StorageFull.into());
    let file = SealedFile::new(data.path(), Backups::Included).excluding_with(refuses);
    file.replace(&sealed(1, 40)).unwrap();
    assert_eq!(file.read().unwrap(), Some(sealed(1, 40)));
}

/// For the log: the kind alone, such as a full disk, doesn't tell what was being done.
#[test]
fn key_an_error_of_the_file_says_at_which_step_and_no_path() {
    let data = Data::new("key-steps");
    let refuses = |_: &Path| Err(ErrorKind::StorageFull.into());
    let refusing = data.file().excluding_with(refuses);
    let one = sealed(1, 40);
    let mut errors = vec![refusing.replace(&one).unwrap_err()];
    // A file where the folder goes.
    fs::remove_dir_all(data.folder()).unwrap();
    fs::write(data.folder(), "").unwrap();
    errors.push(data.file().replace(&one).unwrap_err());
    fs::remove_file(data.folder()).unwrap();
    // A folder in the place of the new file, and then of the file.
    fs::create_dir_all(data.new_path().join("full")).unwrap();
    errors.push(data.file().replace(&one).unwrap_err());
    fs::remove_dir_all(data.new_path()).unwrap();
    fs::create_dir_all(data.path().join("full")).unwrap();
    errors.push(data.file().replace(&one).unwrap_err());
    errors.push(data.file().read().unwrap_err());
    errors.push(data.file().delete().unwrap_err());
    let steps = [
        "keeping it out of the backups",
        "making its folder",
        "writing it",
        "putting it in its place",
        "reading it",
        "deleting it",
    ];
    assert_eq!(errors.len(), steps.len());
    let whole = format!("keeping it out of the backups: {}", ErrorKind::StorageFull);
    assert_eq!(errors[0].to_string(), whole);
    for (error, step) in errors.iter().zip(steps) {
        let said = error.to_string();
        assert!(said.starts_with(&format!("{step}: ")), "{said}");
        assert!(!said.contains("key-steps"), "{said}");
    }
}

/// The fake does what the tests, here and in S1, trust it to do.
#[test]
fn key_a_fake_chip_fails_in_each_way_and_never_takes_longer_than_its_limit() {
    let chip = FakeChip::default();
    let limit = Duration::from_millis(200);
    let secret = Secret::new(b"made up".to_vec());
    let good = chip.seal(Purpose::DeviceKey, &secret, limit).unwrap();
    let open = |sealed: &Sealed| {
        let opened = chip.open(Purpose::DeviceKey, sealed, limit);
        opened.map(|secret| secret.as_bytes().to_vec())
    };
    assert_eq!(open(&good), Ok(b"made up".to_vec()));
    for failure in [
        ChipError::NoChip,
        ChipError::NotNow,
        ChipError::CannotOpen,
        ChipError::UnknownFormat,
    ] {
        chip.fail(Some(failure));
        assert_eq!(open(&good), Err(failure));
        let sealed = chip.seal(Purpose::DeviceKey, &secret, limit);
        assert_eq!(sealed, Err(failure));
    }
    chip.fail(None);
    chip.take(Duration::from_secs(60));
    let since = Instant::now();
    assert_eq!(open(&good), Err(ChipError::NotNow));
    assert!(since.elapsed() >= limit && since.elapsed() < Duration::from_secs(10));
    assert_eq!(chip.limits(), [limit; 11]);
}
