//! Two Macs find each other, and say no more than they should.

use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Instant;

use mrk_net::*;
use pretty_assertions::{assert_eq, assert_ne};

use super::air::*;
use crate::sessions::example;
use crate::support::*;

#[test]
fn ac01_two_processes_find_each_other_and_one_connects() {
    let air = Air::new();
    let other = Command::new(example("discovery_peer"))
        .arg(air.port.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let mut other = Ended(other.unwrap());
    let mut said = BufReader::new(other.0.stdout.take().unwrap()).lines();
    let port: u16 = said.next().unwrap().unwrap().parse().unwrap();
    let theirs = id_in(&air.first_announced());

    let mac = air.mac(Limits::default());
    let _searching = mac.search().unwrap();
    let found = until("the other Mac", &mac, |n| !n.macs.is_empty());
    assert_eq!(names(&found), ["MacBook Air de Ana"]);
    assert_eq!(found.macs[0].addresses, [([127, 0, 0, 1], port).into()]);
    assert_eq!(hex_of(found.macs[0].id), theirs);

    let _announcing = mac.announce(Announcement::paired(40_001)).unwrap();
    assert_eq!(said.next().unwrap().unwrap(), "127.0.0.1:40001 true");
    TcpStream::connect(found.macs[0].addresses[0]).unwrap();
    drop(other.0.stdin.take());
    assert!(other.0.wait().unwrap().success());
}

/// A process that doesn't outlive its test.
struct Ended(Child);

impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn hex_of(id: MacId) -> String {
    id.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn ac02_a_mac_is_silent_unless_told_and_again_once_it_stops() {
    let air = Air::new();
    let mac = air.mac(quick());
    air.say(&question());
    assert_eq!(mac.next(ms(500)).unwrap(), None);
    assert_eq!(air.heard(), Vec::<Vec<u8>>::new());

    let announcing = mac.announce(Announcement::paired(40_002)).unwrap();
    let id = id_in(&air.first_announced());
    drop(announcing);
    let goodbye = Said {
        ttl: 0,
        ..Said::paired(&id, 40_002)
    };
    soon("two goodbyes", || air.count(&goodbye.packet()) == 2);
    assert_eq!(air.heard().last(), Some(&goodbye.packet()));
    air.say(&question());
    assert_eq!(air.said_in(ms(800)), Vec::<Vec<u8>>::new());
}

#[test]
fn ac03_a_mac_that_only_searches_asks_and_never_announces() {
    let air = Air::new();
    let mac = air.mac(quick());
    let _searching = mac.search().unwrap();
    soon("a few questions", || air.count(&question()) >= 3);
    air.say(&question());
    air.said_in(ms(600));
    assert_eq!(air.announced(), Vec::<Vec<u8>>::new());
    assert_eq!(air.count(&question()), air.heard().len());

    // The contrast: one that announces does answer.
    let other = air.mac(calm());
    let _announcing = other.announce(Announcement::paired(40_003)).unwrap();
    soon("the announcement and an answer", || {
        air.announced().len() >= 2
    });
}

#[test]
fn ac04_every_byte_sent_is_one_of_the_four_records() {
    let air = Air::new();
    let mac = air.mac(calm());
    let announcing = mac.announce(Announcement::paired(40_004)).unwrap();
    let first = air.first_announced();
    let paired = Said::paired(&id_in(&first), 40_004);
    assert_eq!(first, paired.packet());
    air.say(&question());
    soon("an answer", || air.count(&paired.packet()) == 2);

    let name = named("MacBook Air de Ana");
    let shown = host(Limits::default());
    let port = shown.local_address().port();
    let showing = mac.announce(Announcement::showing_code(&shown, name));
    drop(announcing); // Replaced already, so this one ends nothing.
    let is_new = |p: &Vec<u8>| *p != paired.packet();
    soon("the code", || air.announced().iter().any(is_new));
    let code = air.announced().into_iter().find(is_new).unwrap();
    let showing_code = Said::showing(
        &paired.id,
        port,
        &mark_in(&code),
        "MacBook Air de Ana".as_bytes(),
    );
    assert_eq!(code, showing_code.packet());
    assert!(code.len() < 600);
    drop(showing);
    // It says neither the name nor the mark again.
    let goodbye = Said {
        ttl: 0,
        ..Said::paired(&paired.id, port)
    };
    soon("goodbye", || air.count(&goodbye.packet()) == 2);
    assert_eq!(air.heard().len(), 5, "something else was said");

    let host = Command::new("hostname").output().unwrap().stdout;
    let host = String::from_utf8(host).unwrap().to_lowercase();
    let host = host.trim().split('.').next().unwrap().to_owned();
    assert!(!host.is_empty());
    for packet in air.heard() {
        let text = String::from_utf8_lossy(&packet).to_lowercase();
        assert!(!text.contains(&host), "the computer's own name is said");
    }
}

#[test]
fn ac05_the_readable_name_is_said_only_while_a_code_shows() {
    let air = Air::new();
    let mac = air.mac(quick());
    let mut marks = Vec::new();
    for _ in 0..3 {
        let name = named("MacBook Air de Ana");
        // After the last round's goodbye.
        let before = air.announced().len();
        let host = host(Limits::default());
        let port = host.local_address().port();
        let _showing = mac.announce(Announcement::showing_code(&host, name));
        let code = || {
            let mut new = air.announced().into_iter().skip(before);
            new.find(|p| find(p, b"code="))
        };
        soon("the code", || code().is_some());
        let packet = code().unwrap();
        assert!(find(&packet, b"MacBook Air de Ana"));
        let mark = mark_in(&packet);
        assert!(!marks.contains(&mark), "a new code has the same mark");
        marks.push(mark);
        let _paired = mac.announce(Announcement::paired(port)).unwrap();
        let paired = Said::paired(&id_in(&packet), port).packet();
        soon("no code any more", || air.heard().last() == Some(&paired));
        for later in air.said_in(ms(500)) {
            assert!(!find(&later, b"MacBook") && !find(&later, b"code="));
        }
    }
}

#[test]
fn a_readable_name_ends_with_its_code_and_nobody_has_to_say_so() {
    let air = Air::new();
    let short = Limits {
        code_life: ms(1_000),
        ..quick()
    };
    let mac = air.mac(short.clone());
    let start = Instant::now();
    let host = host(short.clone());
    let port = host.local_address().port();
    let _showing = mac.announce(Announcement::showing_code(&host, named("Mac de Ana")));
    let goodbye = Said {
        ttl: 0,
        ..Said::paired(&id_in(&air.first_announced()), port)
    };
    soon("goodbye", || air.count(&goodbye.packet()) == 2);
    assert!(start.elapsed() >= short.code_life);
    assert_eq!(air.said_in(ms(1_000)), Vec::<Vec<u8>>::new());

    // Nor does announcing it late, or again, give it more time.
    for _ in 0..2 {
        let _again = mac.announce(Announcement::showing_code(&host, named("Mac de Ana")));
        assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());
    }

    // That of a paired Mac has no end.
    let _paired = mac.announce(Announcement::paired(port)).unwrap();
    air.said_in(ms(1_500));
    assert!(!air.said_in(ms(1_000)).is_empty());
}

#[test]
fn ac06_the_random_name_is_new_for_each_launch_and_kept_during_it() {
    let air = Air::new();
    // All open until the end, or two could have the same port.
    let hosts = [(); 6].map(|()| host(Limits::default()));
    for hosts in hosts.chunks(2) {
        let mac = air.mac(quick());
        for host in hosts {
            let port = host.local_address().port();
            let name = named("Mac mini");
            let _showing = mac.announce(Announcement::showing_code(host, name));
            let is_there = |p: &Vec<u8>| find(p, &port.to_be_bytes());
            soon("the code", || air.announced().iter().any(is_there));
        }
    }
    let mut ids: Vec<_> = air.announced().iter().map(|p| id_in(p)).collect();
    ids.dedup();
    assert_eq!(
        ids.len(),
        3,
        "it changed during a launch, or didn't between two"
    );
    assert_ne!(ids[0], ids[2]);
}

#[test]
fn ac07_the_list_keeps_its_order_and_tells_a_new_code() {
    let air = Air::new();
    let mac = air.mac(calm());
    let _searching = air.search(&mac);
    // Two from the raw device, the most one address may have, so a third comes only once one goes.
    let ana = Said::showing(&id(9), 40_009, "0000000a", b"Mac de Ana");
    let paired = Said::paired(&id(1), 40_010);
    air.say(&ana.packet());
    until("the first", &mac, |n| names(n) == ["Mac de Ana"]);
    air.say(&paired.packet());
    let both = until("the second", &mac, |n| n.macs.len() == 2);
    assert_eq!(names(&both), ["Mac de Ana", "-"]);

    let again = Said::showing(&id(9), 40_011, "0000000b", b"Mac de Ana");
    air.say(&again.packet());
    let newer = until("the new code", &mac, |n| {
        n.macs[0].code != both.macs[0].code
    });
    assert_eq!(names(&newer), ["Mac de Ana", "-"]);
    assert_eq!(newer.macs[0].id, both.macs[0].id);
    assert_eq!(newer.macs[0].addresses[0].port(), 40_011);

    air.say(&Said { ttl: 0, ..again }.packet());
    until("the first has gone", &mac, |n| names(n) == ["-"]);
    air.say(&ana.packet());
    until("it is back, last", &mac, |n| {
        names(n) == ["-", "Mac de Ana"]
    });
}

#[test]
fn ac08_a_mac_that_vanishes_leaves_however_long_it_claimed() {
    let air = Air::new();
    let mac = air.mac(quick());
    let _searching = air.search(&mac);
    let a_year = Said {
        ttl: 31_536_000,
        ..Said::showing(&id(1), 40_012, "0000000a", b"Mac mini")
    };
    let start = Instant::now();
    air.say(&a_year.packet());
    until("it is there", &mac, |n| n.macs.len() == 1);
    until("it has gone", &mac, |n| n.macs.is_empty());
    assert!(start.elapsed() >= quick().announced_life);
    assert_eq!(Limits::default().announced_life.as_secs(), 120);
}

#[test]
fn ac09_a_mac_never_finds_itself() {
    let air = Air::new();
    let mac = air.mac(quick());
    let _searching = air.search(&mac);
    let name = named("Este Mac");
    let host = host(Limits::default());
    let _showing = mac.announce(Announcement::showing_code(&host, name));
    let own = air.first_announced();
    air.say(&own);
    air.say(&Said::paired(&id(1), 40_014).packet());
    let mut most = 0;
    let start = Instant::now();
    while start.elapsed() < ms(1_500) {
        if let Some(nearby) = mac.next(ms(100)).unwrap() {
            assert!(names(&nearby).iter().all(|name| *name == "-"));
            most = most.max(nearby.macs.len());
        }
    }
    assert_eq!(most, 1, "only the other one");
}

#[test]
fn ac19_closing_ends_it_all_within_a_second_and_another_can_start() {
    let air = Air::new();
    for (announces, searches) in [(false, false), (true, false), (false, true), (true, true)] {
        let mac = Arc::new(air.mac(quick()));
        let before = air.announced().len();
        let announcement = Announcement::paired(40_015);
        let announcing = announces.then(|| mac.announce(announcement).unwrap());
        let searching = searches.then(|| mac.search().unwrap());
        if announces {
            soon("an announcement", || air.announced().len() > before);
        }
        let waiting = mac.clone();
        let waits = std::thread::spawn(move || while let Ok(_state) = waiting.next(PATIENCE) {});
        let start = Instant::now();
        mac.close();
        let took = start.elapsed();
        assert!(took < ms(1_000), "{took:?}");
        in_time(move || waits.join().unwrap());
        assert_eq!(mac.next(ms(1)), Err(NetError::Closed));
        assert!(mac.search().is_err() && mac.announce(Announcement::paired(40_015)).is_err());
        if announces {
            // The second goodbye goes 250 ms after the first, and closing waits for it.
            assert!(took >= ms(250), "{took:?}");
            let last = air.heard().pop().unwrap();
            let said = Said::paired(&id_in(&last), 40_015);
            let goodbye = Said { ttl: 0, ..said }.packet();
            soon("two goodbyes", || air.count(&goodbye) == 2);
        }
        drop((announcing, searching));
        assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());
    }
}

#[test]
fn a_mac_that_announces_does_not_answer_its_own_questions() {
    let air = Air::new();
    let mac = air.mac(calm());
    let _announcing = mac.announce(Announcement::paired(40_028)).unwrap();
    let _searching = mac.search().unwrap();
    soon("two questions", || air.count(&question()) >= 2);
    air.said_in(ms(300));
    assert_eq!(air.announced().len(), 1);
}

#[test]
fn a_new_search_asks_at_once_and_begins_from_nothing() {
    let air = Air::new();
    let slow = Limits {
        first_ask: PATIENCE,
        // Nothing that goes out proves that the network works: only the search itself can wake
        // whoever waits.
        proved_after: PATIENCE,
        ..quick()
    };
    let mac = Arc::new(air.mac(slow));
    let first = air.search(&mac);
    let other = Said::showing(&id(1), 40_029, "0000000a", b"Mac mini").packet();
    air.say(&other);
    until("it is there", &mac, |n| names(n) == ["Mac mini"]);
    until_still(&mac);

    // Whoever is waiting is told at once.
    let waiting = mac.clone();
    let waits = std::thread::spawn(move || waiting.next(PATIENCE).unwrap().unwrap());
    std::thread::sleep(ms(200));
    let asked = air.count(&question());
    let start = Instant::now();
    let second = mac.search().unwrap();
    let told = in_time(move || waits.join().unwrap());
    assert!(start.elapsed() < ms(1_000), "{:?}", start.elapsed());
    assert!(told.macs.is_empty() && told.network == Network::Unknown);
    soon("a question", || air.count(&question()) > asked);
    drop(first); // Replaced already, so this one ends nothing.
    let start = Instant::now();
    while start.elapsed() < ms(600) {
        if let Some(nearby) = mac.next(ms(100)).unwrap() {
            assert_eq!(names(&nearby), [""; 0], "what the first one found");
        }
    }
    air.say(&other);
    until("it is there again", &mac, |n| names(n) == ["Mac mini"]);
    until_still(&mac);

    let _announcing = mac.announce(Announcement::paired(40_030)).unwrap();
    drop(second);
    let after = mac.next(ms(0)).unwrap().expect("a change");
    assert!(after.macs.is_empty());
}

/// The network's state doesn't change, so only the search itself can wake whoever waits.
#[test]
fn a_new_search_tells_what_is_known_at_once() {
    let air = Air::new();
    let mac = Arc::new(air.mac(quick()));
    let _announcing = mac.announce(Announcement::paired(40_032)).unwrap();
    let first = air.search(&mac);
    air.say(&Said::showing(&id(1), 40_033, "0000000a", b"Mac mini").packet());
    until("it is there and the network works", &mac, |n| {
        names(n) == ["Mac mini"] && n.network == Network::Working
    });
    // Nobody announces it again, so it goes.
    until("it has gone", &mac, |n| n.macs.is_empty());
    until_still(&mac);

    let waiting = mac.clone();
    let waits = std::thread::spawn(move || waiting.next(PATIENCE).unwrap().unwrap());
    std::thread::sleep(ms(200));
    let start = Instant::now();
    let _second = mac.search().unwrap();
    let told = in_time(move || waits.join().unwrap());
    assert!(start.elapsed() < ms(1_000), "{:?}", start.elapsed());
    assert!(told.macs.is_empty() && told.network == Network::Working);
    drop(first);
}

/// Until nothing has changed for a while.
fn until_still(mac: &Discovery) {
    while mac.next(ms(300)).unwrap().is_some() {}
}
