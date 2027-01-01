//! The two words about joining (X-807, X-809). Who decides them and stores them is C2.

use std::sync::Arc;
use std::thread;

use mrk_net::JoinWord::{Leaving, Staying};
use mrk_net::{Farewell, Frame, JoinWord};
use pretty_assertions::assert_eq;
use serde_json::json;

use crate::air::ms;
use crate::fake::{APPLY, Words, holds};
use crate::mac::{Mac, Net};
use crate::wire::{batch, within};

fn joining(net: &Net) -> (Mac, Arc<Words>) {
    let words = Arc::new(Words::default());
    let given = words.clone();
    let mac = net.mac_with(1, 2, |setup| setup.joining = Some(given));
    (mac, words)
}

fn say(words: &Words, word: Option<JoinWord>) {
    *words.to_say.lock().unwrap() = word;
}

#[test]
fn staying_is_confirmed_only_once_stored_and_as_often_as_it_is_said() {
    let net = Net::new("staying");
    let (mac, words) = joining(&net);
    *words.refuses.lock().unwrap() = true;
    let mut peer = mac.peer();
    peer.catches_up();
    peer.send(Frame::Word(Staying));
    peer.hears_nothing_for(ms(1_500));
    drop(peer);

    *words.refuses.lock().unwrap() = false;
    for times in 1..=2 {
        let mut peer = mac.peer();
        peer.catches_up();
        peer.send(Frame::Word(Staying));
        peer.gets(&Frame::Heard(Staying));
        assert_eq!(*words.heard.lock().unwrap(), vec![Staying; times]);
    }
}

/// The other Mac says it again only at another connection, so this one must end. Up to date or not.
#[test]
fn a_word_that_could_not_be_stored_does_not_wait_for_ever() {
    let net = Net::new("not-stored");
    for word in [Staying, Leaving] {
        let words = Arc::new(Words::default());
        *words.refuses.lock().unwrap() = true;
        let given = words.clone();
        let mac = net.mac_with(1, 2, |setup| {
            setup.joining = Some(given);
            setup.renews_after = ms(2_000);
        });
        let mut peer = mac.peer();
        peer.catches_up();
        mac.is_up_to_date();
        peer.send(Frame::Word(word));
        assert!(peer.end().is_empty(), "{word:?} was answered");

        *words.refuses.lock().unwrap() = false;
        let mut peer = mac.peer();
        peer.greets(0);
        peer.gets(&Frame::NothingMore);
        peer.send(Frame::Word(word));
        peer.gets(&Frame::Heard(word));
    }
}

#[test]
fn with_nobody_behind_it_a_word_is_not_answered() {
    let net = Net::new("nobody");
    let mac = net.mac(1, 2);
    let mut peer = mac.peer();
    peer.catches_up();
    peer.send(Frame::Word(Staying));
    peer.hears_nothing_for(ms(1_500));
}

#[test]
fn its_own_word_is_said_at_each_connection_until_it_is_confirmed() {
    let net = Net::new("own-word");
    let (mut mac, words) = joining(&net);
    // Cancelled before: it is never said.
    let mut peer = mac.peer();
    peer.catches_up();
    peer.hears_nothing_for(ms(1_500));

    say(&words, Some(Staying));
    peer.gets(&Frame::Word(Staying));
    // Lost, and then the app dies.
    drop(peer);
    let peer = mac.peer();
    peer.gets(&Frame::Word(Staying));
    drop(peer);
    mac.reopen(&net);
    let mut peer = mac.peer();
    peer.gets(&Frame::Word(Staying));
    assert!(words.confirmed.lock().unwrap().is_empty());
    peer.send(Frame::Heard(Staying));
    within(ms(5_000), "the confirmation", || {
        *words.confirmed.lock().unwrap() == [Staying]
    });
    peer.catches_up();
    peer.hears_nothing_for(ms(1_500));
}

#[test]
fn the_other_one_leaving_is_heard_once_and_ends_it() {
    let net = Net::new("leaving");
    for is_first in [true, false] {
        let (mac, words) = joining(&net);
        let mut peer = mac.peer();
        if !is_first {
            peer.catches_up();
            mac.is_up_to_date();
        }
        let calls = mac.engine.calls();
        peer.send(Frame::Word(Leaving));
        peer.gets(&Frame::Heard(Leaving));
        peer.gets(&Frame::Closing(Farewell::Unpaired));
        assert!(peer.end().is_empty());
        assert_eq!(*words.heard.lock().unwrap(), [Leaving]);
        assert_eq!(mac.engine.calls(), calls);
    }
}

/// Not stored, it isn't answered, but what it says holds on this connection.
#[test]
fn after_the_other_one_leaves_nothing_is_sent_to_it() {
    let net = Net::new("leaving-unstored");
    let (mac, words) = joining(&net);
    *words.refuses.lock().unwrap() = true;
    let mut peer = mac.peer();
    peer.catches_up();
    peer.send(Frame::Word(Leaving));
    peer.hears_nothing_for(ms(500));
    mac.engine.add(b"propio");
    peer.hears_nothing_for(ms(2_000));
}

#[test]
fn a_mac_that_leaves_sends_no_batch_and_applies_none() {
    let net = Net::new("leaves");
    let (mac, words) = joining(&net);
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    say(&words, Some(Leaving));
    peer.gets(&Frame::Word(Leaving));
    mac.engine.add(b"propio");
    peer.send(batch(0, b"ajeno"));
    peer.hears_nothing_for(ms(2_500));
    assert_eq!(mac.engine.count(APPLY), 0);
    drop(peer);

    // In the hello's place.
    let mut peer = mac.peer();
    peer.gets(&Frame::Word(Leaving));
    peer.send(Frame::Hello(holds(0)));
    peer.hears_nothing_for(ms(1_500));
    peer.send(Frame::Heard(Leaving));
    within(ms(5_000), "the confirmation", || {
        *words.confirmed.lock().unwrap() == [Leaving]
    });
}

/// The other Mac may never come back to say it again.
#[test]
fn a_word_that_came_just_before_the_end_counts() {
    let net = Net::new("last-words");
    for is_told in [true, false] {
        let (mac, words) = joining(&net);
        let mut peer = mac.peer();
        peer.catches_up();
        say(&words, Some(Staying));
        peer.gets(&Frame::Word(Staying));
        let door = mac.engine.door.lock().unwrap();
        peer.send(batch(0, b"ajeno"));
        within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
        peer.send(Frame::Heard(Staying));
        peer.send(Frame::Word(Staying));
        if is_told {
            peer.send(Frame::Closing(Farewell::UpdateMine));
        }
        drop(peer);
        thread::sleep(ms(500));
        drop(door);
        within(ms(5_000), "both words", || {
            *words.confirmed.lock().unwrap() == [Staying]
                && *words.heard.lock().unwrap() == [Staying]
        });
    }
}

/// It was still waiting when a restore ended the pairing.
#[test]
fn a_word_from_before_a_restore_is_not_given() {
    let net = Net::new("restored");
    let (mac, words) = joining(&net);
    let passphrase = "una frase inventada para probar";
    let input = json!({ "folder": mac.dir, "passphrase": passphrase });
    let made = mac.ok("backup_create", json!({ "input": input }));
    let backup = mac.dir.join(made["fileName"].as_str().unwrap());
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    let door = mac.engine.door.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
    peer.send(Frame::Word(Staying));
    drop(peer);
    thread::sleep(ms(500));
    let input = json!({ "path": backup, "passphrase": passphrase });
    mac.ok("backup_restore", json!({ "input": input }));
    drop(door);
    within(ms(5_000), "the engine's answer", || {
        mac.engine.refused() == 1
    });
    thread::sleep(ms(300));
    assert!(words.heard.lock().unwrap().is_empty());
}

#[test]
fn both_may_leave_at_once() {
    let net = Net::new("both-leave");
    let (mac, words) = joining(&net);
    say(&words, Some(Leaving));
    let mut peer = mac.peer();
    peer.gets(&Frame::Word(Leaving));
    peer.send(Frame::Word(Leaving));
    peer.gets(&Frame::Heard(Leaving));
    peer.gets(&Frame::Closing(Farewell::Unpaired));
}
