//! Anyone on the network can say anything (T4, T5, T6, T11).

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

use mrk_net::*;
use pretty_assertions::assert_eq;

use super::air::*;
use crate::privacy::{logged, shows};
use crate::support::*;

#[test]
fn ac13_an_announcement_can_not_point_at_another_device() {
    let air = Air::new();
    let mac = air.mac(calm());
    let _searching = air.search(&mac);
    air.say(&Said::paired(&id(1), 80).packet());
    air.say(&Said::paired(&id(2), 1_023).packet());
    let elsewhere = Said {
        address: [192, 168, 1, 1],
        ..Said::paired(&id(3), 1_024)
    };
    air.say(&elsewhere.packet());
    let found = until("the third", &mac, |n| !n.macs.is_empty());
    assert_eq!(found.macs.len(), 1, "one with a system port was believed");
    assert_eq!(found.macs[0].addresses, [([127, 0, 0, 1], 1_024).into()]);
}

/// Tells the flood to end, also when the test fails.
struct Ends<'a>(&'a AtomicBool);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[test]
fn ac14_an_endless_flood_changes_nothing_and_does_not_hold_the_closing() {
    let air = Air::new();
    let mac = air.mac(Limits::default());
    let _searching = air.search(&mac);
    let _announcing = mac.announce(Announcement::paired(40_019)).unwrap();
    air.say(&Said::showing(&id(1), 40_020, "0000000a", b"Mac mini").packet());
    until("the real one", &mac, |n| names(n) == ["Mac mini"]);
    let is_over = AtomicBool::new(false);
    thread::scope(|scope| {
        for lane in 1..=2 {
            let (air, is_over) = (&air, &is_over);
            scope.spawn(move || {
                let mut n = lane * 10_000_000;
                while !is_over.load(Ordering::Relaxed) {
                    n += 1;
                    let forged = Said {
                        ttl: u32::MAX,
                        ..Said::showing(&id(n), 40_021, "0000000b", b"Falso")
                    };
                    // The system may refuse some when its buffers are full.
                    for packet in [forged.packet(), Said::paired(&id(7), 40_022).packet()] {
                        air.try_say(&packet);
                    }
                }
            });
        }
        let _ends = Ends(&is_over);
        let start = Instant::now();
        while start.elapsed() < ms(3_000) {
            if let Some(nearby) = mac.next(ms(100)).unwrap() {
                assert!(nearby.macs.len() <= 16);
                assert_eq!(names(&nearby)[0], "Mac mini");
            }
        }
        let start = Instant::now();
        mac.close();
        let took = start.elapsed();
        assert!(took < ms(1_000), "{took:?}");
    });
}

#[test]
fn ac15_a_thousand_questions_get_one_answer() {
    let air = Air::new();
    let mac = air.mac(calm());
    let _announcing = mac.announce(Announcement::paired(40_023)).unwrap();
    let packet = air.first_announced();
    let start = Instant::now();
    for _ in 0..1_000 {
        air.try_say(&question());
    }
    soon("an answer", || air.count(&packet) == 2);
    thread::sleep(ms(500));
    // One a second: a busy machine may take longer than one.
    let answers = air.count(&packet) - 1;
    let seconds = start.elapsed().as_secs() as usize;
    assert!(
        (1..=1 + seconds).contains(&answers),
        "{answers} in {seconds}"
    );
}

/// Few enough to be all read, one in each of its turns.
#[test]
fn questions_one_after_another_get_one_answer_a_second_too() {
    let air = Air::new();
    let mac = air.mac(calm());
    let _announcing = mac.announce(Announcement::paired(40_031)).unwrap();
    let packet = air.first_announced();
    let start = Instant::now();
    for _ in 0..15 {
        air.say(&question());
        thread::sleep(ms(50));
    }
    thread::sleep(ms(100));
    let answers = air.count(&packet) - 1;
    let seconds = start.elapsed().as_secs() as usize;
    assert!(
        (1..=1 + seconds).contains(&answers),
        "{answers} in {seconds}"
    );
}

#[test]
fn ac16_packets_that_make_no_sense_are_ignored() {
    let air = Air::new();
    let mac = air.mac(calm());
    let _searching = air.search(&mac);
    let good = Said::showing(&id(1), 40_024, "0000000a", b"Mac mini").packet();
    let to_itself = [&good[..12], &[192, 12, 0, 12, 0, 1]].concat();
    let many = [&[0, 0, 132, 0, 0, 0, 255, 255, 0, 0, 0, 0][..], &good[12..]].concat();
    let mut large = good.clone();
    large.resize(8_000, 0);
    for bad in [
        &[][..],
        &[0; 11],
        &[255; 1_472],
        &good[..good.len() / 2],
        &good[..good.len() - 1],
        &to_itself,
        &many,
        &large,
    ] {
        air.say(bad);
    }
    thread::sleep(ms(300));
    assert!(mac.next(ms(300)).unwrap().is_none_or(|n| n.macs.is_empty()));
    air.say(&good);
    until("the real one", &mac, |n| names(n) == ["Mac mini"]);
}

#[test]
fn ac17_a_name_arrives_clean_on_one_line_and_not_too_long() {
    let air = Air::new();
    let mac = air.mac(calm());
    let _searching = air.search(&mac);
    let dirty = "  Mac\u{202e}\u{200b} de\r\n\tAna\u{7}\u{2028}\u{feff}  ";
    air.say(&Said::showing(&id(1), 40_025, "0000000a", "\u{202e}\n ".as_bytes()).packet());
    air.say(&Said::showing(&id(2), 40_025, "0000000a", &[255, 254]).packet());
    air.say(&Said::showing(&id(3), 40_025, "0000000a", dirty.as_bytes()).packet());
    let long = "ñ".repeat(120);
    air.say(&Said::showing(&id(4), 40_025, "0000000a", long.as_bytes()).packet());
    let found = until("both", &mac, |n| n.macs.len() == 2);
    assert_eq!(names(&found), ["Mac de Ana", &"ñ".repeat(40)]);

    // What this Mac says is cleaned the same way.
    assert_eq!(named(dirty).as_str(), "Mac de Ana");
    assert_eq!(named(&"a".repeat(500)).as_str(), "a".repeat(40));
    assert!(ReadableName::new("\u{202e}\n ").is_none());
    assert!(ReadableName::new("").is_none());
}

#[test]
fn ac18_nothing_found_or_said_is_logged_or_printed() {
    logged();
    let air = Air::new();
    let mac = air.mac(quick());
    let mark = "Computador de Pudahuel";
    let mut printed = format!("{:?} {:?}", mac, named(mark));
    let host = host(Limits::default());
    let port = host.local_address().port().to_string();
    let announcement = Announcement::showing_code(&host, named(mark));
    printed += &format!("{announcement:?}");
    let showing = mac.announce(announcement).unwrap();
    let searching = air.search(&mac);
    air.say(&Said::showing(&id(usize::MAX), 40_027, "0000000a", b"Notebook de Renca").packet());
    let found = until("the other", &mac, |n| n.macs.len() == 1);
    printed += &format!("{showing:?} {searching:?} {found:?} {:?}", found.macs[0]);
    let first = air.first_announced();
    let (own, own_mark) = (id_in(&first), mark_in(&first));
    for _ in 0..100 {
        air.say(&question());
    }
    soon("those left unread are counted", || {
        air.say(&question());
        logged().contains("packets dropped")
    });
    drop((showing, searching));
    let (_list, absent) = changing(vec![interface("en-roto", [192, 0, 2, 1])]);
    let blocked = Discovery::on(air.port, absent, quick()).unwrap();
    let _searching = blocked.search().unwrap();
    until("blocked", &blocked, |n| n.network == Network::Blocked);

    for event in [
        "announcing",
        "searching",
        "found",
        "blocked",
        "an interface fails",
    ] {
        soon(event, || {
            let all = logged();
            let mut lines = all.lines();
            lines.any(|line| line.contains("mrk_net::discovery") && line.contains(event))
        });
    }
    // Without the time of each line, whose digits could be those of a port.
    let log = logged();
    let lines = log
        .lines()
        .map(|line| line.split_once(' ').unwrap_or(("", line)).1);
    let all = lines.collect::<Vec<_>>().join("\n") + &printed;
    for secret in [
        mark,
        "Notebook de Renca",
        &own,
        &own_mark,
        &id(usize::MAX)[16..],
    ] {
        // Four letters in a row are in many words, so these are searched whole.
        assert!(!all.contains(secret), "it is printed: {secret}");
    }
    assert!(!shows(&printed, mark.as_bytes()));
    for place in [
        "en-prueba",
        "en-roto",
        "127.0.0.1",
        "192.0.2.1",
        &port,
        "40027",
    ] {
        assert!(!all.contains(place), "a place is printed: {place}");
    }
}
