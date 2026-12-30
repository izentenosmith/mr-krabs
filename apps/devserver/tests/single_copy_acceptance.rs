//! X-926 acceptance tests: one copy of the app at a time on the same data. Each copy is a
//! devserver of its own process on a real database file. Written from the brief before the code.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const DATABASE: &str = "mrkrabs.sqlite";
const LOCK: &str = "mrkrabs.lock";
const PASS: &str = "correct horse battery staple";
/// Only catches a hang.
const LONGEST: Duration = Duration::from_secs(30);

// ───────────────────────────── helpers ─────────────────────────────

/// A folder of this test's own: `data/` for the app, and beside it what isn't its data.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("mrk-single-copy-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data")).unwrap();
        fs::create_dir_all(root.join("backups")).unwrap();
        Self(root)
    }
    fn data(&self) -> PathBuf {
        self.0.join("data")
    }
    fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }
    /// Every entry of the data folder with its bytes.
    fn contents(&self) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(self.data())
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name().into_string().unwrap();
                (name, fs::read(entry.path()).unwrap())
            })
            .collect()
    }
    fn has_lock_file(&self) -> bool {
        self.data().join(LOCK).is_file()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One copy of the app, whatever became of it.
struct Instance {
    process: Child,
    /// Once it answers.
    address: Option<SocketAddr>,
    output: PathBuf,
}

/// It doesn't outlive its test.
impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

enum Outcome {
    Answers,
    Exited(Option<i32>),
}

impl Instance {
    fn launch(folder: &Folder, database: &str) -> Self {
        static LAUNCHED: AtomicU32 = AtomicU32::new(0);
        let number = LAUNCHED.fetch_add(1, Ordering::Relaxed);
        let output = folder.0.join(format!("output-{number}.txt"));
        let out = File::create(&output).unwrap();
        let process = Command::new(env!("CARGO_BIN_EXE_mrk-devserver"))
            .env("MRK_DB_PATH", folder.data().join(database))
            // The system picks a free port, and the devserver logs which.
            .env("MRK_BIND", "127.0.0.1:0")
            .env("RUST_LOG", "info")
            .env("NO_COLOR", "1")
            .stdout(Stdio::from(out.try_clone().unwrap()))
            .stderr(Stdio::from(out))
            .spawn()
            .unwrap();
        Self {
            process,
            address: None,
            output,
        }
    }

    fn outcome(&mut self) -> Outcome {
        let start = Instant::now();
        loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                return Outcome::Exited(status.code());
            }
            self.address = self.logged_address();
            if self.address.is_some() {
                return Outcome::Answers;
            }
            assert!(start.elapsed() < LONGEST, "it neither answers nor exits");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The address in its log, which only this process can have written. It listens by then.
    fn logged_address(&self) -> Option<SocketAddr> {
        let printed = self.printed();
        let ready = printed
            .split_inclusive('\n')
            .find(|line| line.contains("devserver ready") && line.ends_with('\n'))?;
        let (_, address) = ready.split_once(" bind=")?;
        Some(address.split_whitespace().next()?.parse().unwrap())
    }

    /// A copy that has to open.
    fn start(folder: &Folder, database: &str) -> Self {
        let mut copy = Self::launch(folder, database);
        if let Outcome::Exited(code) = copy.outcome() {
            panic!(
                "the app didn't open, exit code {code:?}: {}",
                copy.printed()
            );
        }
        copy
    }

    fn printed(&self) -> String {
        fs::read_to_string(&self.output).unwrap()
    }

    /// SIGKILL: the process gets no chance to clean up.
    fn kill(mut self) {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
    }

    /// SIGTERM: a normal stop. Returns what it printed.
    fn stop(mut self) -> String {
        let sent = Command::new("kill")
            .args(["-TERM", &self.process.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        let start = Instant::now();
        while self.process.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < LONGEST, "it never stopped");
            std::thread::sleep(Duration::from_millis(50));
        }
        self.printed()
    }

    fn call(&self, command: &str, args: Value) -> (u16, Value) {
        let mut stream = TcpStream::connect(self.address.unwrap()).unwrap();
        stream.set_read_timeout(Some(LONGEST)).unwrap();
        let body = args.to_string();
        let head = format!(
            "POST /api/invoke/{command} HTTP/1.1\r\nhost: 127.0.0.1\r\nconnection: close\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all((head + &body).as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(body).unwrap())
    }

    fn ok(&self, command: &str, args: Value) -> Value {
        let (status, body) = self.call(command, args);
        assert_eq!(status, 200, "{command}: {body}");
        body
    }

    fn create_household(&self) {
        self.ok(
            "household_create",
            json!({ "input": { "name": "Hogar Inventado", "myName": "Persona Inventada",
                               "baseCurrency": "CLP", "locale": "es-CL" } }),
        );
    }

    fn add_account(&self, name: &str) {
        self.ok(
            "account_create",
            json!({ "input": { "name": name, "kind": "checking", "currency": "CLP" } }),
        );
    }

    fn has_account(&self, name: &str) -> bool {
        let accounts = self.ok("account_list", json!({ "query": { "view": "combined" } }));
        let mut accounts = accounts.as_array().unwrap().iter();
        accounts.any(|account| account.to_string().contains(name))
    }

    /// It still answers, and what it writes can be read back.
    fn still_works(&self, new_account: &str) {
        self.add_account(new_account);
        assert!(self.has_account(new_account), "{new_account} was lost");
    }

    /// A backup of everything so far, in `folder`'s backups.
    fn back_up(&self, folder: &Folder) -> PathBuf {
        let made = self.ok(
            "backup_create",
            json!({ "input": { "folder": folder.backups(), "passphrase": PASS } }),
        );
        folder.backups().join(made["fileName"].as_str().unwrap())
    }

    fn restore(&self, backup: &Path, passphrase: &str) -> (u16, Value) {
        self.call(
            "backup_restore",
            json!({ "input": { "path": backup, "passphrase": passphrase } }),
        )
    }
}

/// Starts another copy on `database`: it has to end by itself with an error that says the app is
/// already open and names no path.
fn assert_second_copy_is_refused(folder: &Folder, database: &str) {
    let mut second = Instance::launch(folder, database);
    let Outcome::Exited(code) = second.outcome() else {
        panic!("a second copy opened the same data");
    };
    let printed = second.printed();
    assert!(
        code.is_some_and(|code| code != 0),
        "exit code {code:?}: {printed}"
    );
    assert!(
        printed.to_lowercase().contains("already open"),
        "it doesn't say why: {printed}"
    );
    assert_names_no_path(folder, &printed);
}

fn assert_names_no_path(folder: &Folder, text: &str) {
    let root = folder.0.file_name().unwrap().to_str().unwrap();
    assert!(!text.contains(root), "a path was printed: {text}");
}

// ───────────────────────────── criteria ─────────────────────────────

#[test]
fn x926_a_second_copy_is_refused_and_the_first_goes_on() {
    let folder = Folder::new("refused");
    let first = Instance::start(&folder, DATABASE);
    first.create_household();

    assert_second_copy_is_refused(&folder, DATABASE);

    first.still_works("Cuenta Inventada");
}

#[test]
fn x926_a_refused_copy_touches_nothing() {
    // No database yet: the refused copy doesn't create one.
    let empty = Folder::new("untouched-empty");
    let lock = File::create(empty.data().join(LOCK)).unwrap();
    lock.try_lock().unwrap();
    assert_second_copy_is_refused(&empty, DATABASE);
    let names: Vec<String> = empty.contents().into_keys().collect();
    assert_eq!(names, [LOCK]);

    // A database in use: every file keeps its bytes, and there is no new one.
    let used = Folder::new("untouched-used");
    let first = Instance::start(&used, DATABASE);
    first.create_household();
    let before = used.contents();
    assert!(before.contains_key(DATABASE));
    assert_second_copy_is_refused(&used, DATABASE);
    let after = used.contents();
    assert!(
        before.keys().eq(after.keys()),
        "{:?} became {:?}",
        before.keys(),
        after.keys()
    );
    for (name, bytes) in &before {
        assert!(after[name] == *bytes, "{name} changed");
    }
}

#[test]
fn x926_the_app_opens_again_after_a_kill_and_after_a_normal_stop() {
    let folder = Folder::new("reopens");
    let first = Instance::start(&folder, DATABASE);
    first.create_household();
    first.add_account("Cuenta Inventada");
    assert_second_copy_is_refused(&folder, DATABASE);
    first.kill();
    assert!(folder.has_lock_file(), "the lock file went with the kill");

    let after_kill = Instance::start(&folder, DATABASE);
    assert!(after_kill.has_account("Cuenta Inventada"));
    assert_second_copy_is_refused(&folder, DATABASE);
    after_kill.stop();
    assert!(folder.has_lock_file(), "the lock file went with the stop");

    let after_stop = Instance::start(&folder, DATABASE);
    assert!(after_stop.has_account("Cuenta Inventada"));
}

#[test]
fn x926_a_restore_keeps_other_copies_out() {
    let folder = Folder::new("restore");
    let first = Instance::start(&folder, DATABASE);
    first.create_household();
    let backup = first.back_up(&folder);
    first.add_account("Cuenta Posterior");

    let (status, body) = first.restore(&backup, PASS);
    assert_eq!(status, 200, "{body}");
    assert!(
        !first.has_account("Cuenta Posterior"),
        "nothing was restored"
    );

    assert_second_copy_is_refused(&folder, DATABASE);
    first.still_works("Cuenta Inventada");
}

#[test]
fn x926_a_refused_restore_keeps_other_copies_out() {
    let folder = Folder::new("refused-restore");
    let first = Instance::start(&folder, DATABASE);
    first.create_household();
    let backup = first.back_up(&folder);

    let (status, body) = first.restore(&backup, "not the passphrase");
    assert_eq!(
        (status, &body["code"]),
        (422, &json!("BACKUP_PASSPHRASE")),
        "{body}"
    );

    assert_second_copy_is_refused(&folder, DATABASE);
    first.still_works("Cuenta Inventada");
}

/// DEC-973: a lock that can't be taken for another reason never keeps anybody out of their data.
#[test]
fn x926_without_a_usable_lock_file_the_app_opens_and_logs_one_warning() {
    let folder = Folder::new("no-lock");
    fs::create_dir(folder.data().join(LOCK)).unwrap();
    let app = Instance::start(&folder, DATABASE);
    app.create_household();
    app.still_works("Cuenta Inventada");

    // All it printed but the ordinary lines, one of which names the database.
    let printed = app.stop();
    let printed: Vec<&str> = printed.lines().filter(|l| !l.contains(" INFO ")).collect();
    let printed = printed.join("\n");
    let is_about_the_lock =
        |line: &&str| line.contains("WARN") && line.to_lowercase().contains("lock");
    assert_eq!(
        printed.lines().filter(is_about_the_lock).count(),
        1,
        "{printed}"
    );
    assert_names_no_path(&folder, &printed);
}

#[test]
fn x926_different_databases_in_one_folder_open_together() {
    let folder = Folder::new("two-databases");
    let one = Instance::start(&folder, "uno.sqlite");
    let two = Instance::start(&folder, "dos.sqlite");
    one.create_household();
    two.create_household();
    one.still_works("Cuenta Uno");
    two.still_works("Cuenta Dos");

    // The rule holds for each of them.
    assert_second_copy_is_refused(&folder, "uno.sqlite");
    assert_second_copy_is_refused(&folder, "dos.sqlite");
}
