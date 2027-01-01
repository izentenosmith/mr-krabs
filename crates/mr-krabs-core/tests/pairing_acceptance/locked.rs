//! REQ-909, the app lock, where it meets the other Mac and the log. The rest of its criteria go
//! over HTTP, in `apps/devserver/src/app_lock_acceptance.rs`.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use mr_krabs_core::{
    AppLock, DatabaseKey, ErrorCode, KeyRefusal, KeySource, LockState, MacReading, MacState,
};
use pretty_assertions::assert_eq;
use serde_json::json;

use crate::air::{Air, ms};
use crate::mac::*;
use crate::privacy::{logged, shows};

/// Gives this answer at once.
struct Chip(Mutex<Result<[u8; 32], KeyRefusal>>);

impl KeySource for Chip {
    fn key(&self) -> Result<DatabaseKey, KeyRefusal> {
        self.0.lock().unwrap().map(DatabaseKey::new)
    }
}

/// Somebody is using the app, unless the Mac is locked.
struct Desk(Mutex<bool>);

impl MacState for Desk {
    fn read(&self) -> MacReading {
        MacReading {
            is_in_front: true,
            since_input: Duration::ZERO,
            is_locked: *self.0.lock().unwrap(),
            awake: Duration::ZERO,
            elapsed: Duration::ZERO,
        }
    }
}

fn chip(key: [u8; 32]) -> Arc<Chip> {
    Arc::new(Chip(Mutex::new(Ok(key))))
}
fn desk() -> Arc<Desk> {
    Arc::new(Desk(Mutex::new(false)))
}
fn refusal(lock: &AppLock, command: &str) -> String {
    let refused = lock.check(command).expect_err("it wasn't refused");
    serde_json::to_value(refused.code).unwrap().to_string()
}

/// Neither app dials yet, so what M8 has today is the door: the paired Mac is let in, and what it
/// opened goes on.
#[test]
fn lock_a_locked_mac_stays_connected_with_the_paired_one() {
    let air = Air::new();
    let (mut first, new) = two("lock", &air);
    pair(&first, &new);
    let its_key = new.keys.key();
    // Only the first one announces, so that the door is its own.
    new.service.close();
    thread::sleep(ms(300));

    let desk = desk();
    let (lock, was_open) = first.restart_locked(chip([7; 32]), desk.clone());
    assert!(!was_open, "it opened the database before the approval");
    let mut opened = None;
    lock.unlock(|app| opened = Some(app));
    first.take(opened.expect("the approval opened nothing"));
    first.has_status(listed(&new));
    let door = first.door(&air);
    let (_sender, mut receiver) = door.knock(&its_key).unwrap().split();

    *desk.0.lock().unwrap() = true;
    assert_eq!(refusal(&lock, "sync_status"), "\"APP_LOCKED\"");
    let (tell, told) = mpsc::channel();
    thread::spawn(move || tell.send(receiver.recv()));
    assert!(
        told.recv_timeout(ms(500)).is_err(),
        "locking ended the session"
    );
    drop(door.knock(&its_key).unwrap());
    assert_eq!(lock.status().state, LockState::Locked);
}

/// Sends `command` while something else holds the app, and locks before its turn comes.
fn refused_in_its_turn(mac: &Mac, lock: &AppLock, desk: &Desk, command: &'static str) {
    let held = mac.app.lock().unwrap();
    let service = mac.service.clone();
    let waiting = thread::spawn(move || service.dispatch(command, json!({})));
    thread::sleep(ms(300));
    assert!(!waiting.is_finished(), "{command} didn't wait for the app");
    *desk.0.lock().unwrap() = true;
    assert_eq!(refusal(lock, command), "\"APP_LOCKED\"");
    drop(held);
    let answer = waiting.join().unwrap();
    let refused = answer.expect_err("it ran while locked");
    assert_eq!(refused.code, ErrorCode::AppLocked, "{command}");
    *desk.0.lock().unwrap() = false;
}

#[test]
fn lock_a_pairing_or_an_unpairing_that_waited_is_refused_if_it_locked_meanwhile() {
    let air = Air::new();
    let (mut first, new) = two("lock-wait", &air);
    let (desk, mut opened) = (desk(), None);
    let (lock, _) = first.restart_locked(chip([7; 32]), desk.clone());
    lock.unlock(|app| opened = Some(app));
    first.take(opened.expect("the approval opened nothing"));
    let approve = || lock.unlock(|_| panic!("a second app"));

    refused_in_its_turn(&first, &lock, &desk, "sync_pair_start");
    assert_eq!(first.call("sync_pairing", json!({})).unwrap(), json!(null));
    approve();
    pair(&first, &new);

    let before = first.others();
    refused_in_its_turn(&first, &lock, &desk, "sync_unpair");
    assert_eq!(first.others(), before);
    first.has_status(listed(&new)); // the link it had cut is back
    approve();
    first.ok("sync_unpair", json!({}));
    first.has_status(alone());
}

#[test]
fn lock_the_key_is_in_no_log_error_debug_or_answer() {
    logged();
    let air = Air::new();
    let mut mac = Mac::of_two("lock-log", "Mac Cerrado", &air);
    // Keys that no other test uses: the log is the whole process's.
    let key: [u8; 32] = std::array::from_fn(|n| 0xa1 ^ (n as u8).wrapping_mul(7));
    let other: [u8; 32] = std::array::from_fn(|n| 0x5c ^ (n as u8).wrapping_mul(11));
    let (chip, desk) = (chip(key), desk());
    let (lock, _) = mac.restart_locked(chip.clone(), desk.clone());

    let mut told = Vec::new();
    let mut opened = None;
    told.push(format!("{:?}", lock.unlock(|app| opened = Some(app))));
    *desk.0.lock().unwrap() = true;
    told.push(format!("{:?}", lock.check("tx_list")));
    *desk.0.lock().unwrap() = false;
    for answer in [Ok(other), Err(KeyRefusal::Cancelled), Ok(key)] {
        *chip.0.lock().unwrap() = answer;
        told.push(format!("{:?}", lock.unlock(|_| panic!("a second app"))));
        told.push(serde_json::to_string(&lock.status()).unwrap());
    }
    told.push(format!("{:?}", DatabaseKey::new(key)));
    told.push(format!("{:?}", DatabaseKey::new(key).as_bytes().len()));

    // Each was logged, in these words and no others: the search below isn't of an empty text.
    let log = logged();
    let said = log.lines().filter_map(|l| l.split_once("app_lock: "));
    let said: BTreeSet<&str> = said.map(|(_, words)| words).collect();
    let here = [
        "locked why=\"start\"",
        "locked why=\"mac_locked\"",
        "unlocked",
        "refused reason=\"other_key\"",
        "refused reason=\"cancelled\"",
    ];
    assert_eq!(said, BTreeSet::from(here));
    // The contrast: a key that was there would be seen.
    assert!(shows(&format!("{key:?}"), &key));
    let all = log + &told.join("\n");
    assert!(!shows(&all, &key), "the key");
    assert!(!shows(&all, &other), "the wrong key");
    assert!(opened.is_some());
}
