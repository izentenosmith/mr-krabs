//! The part of multicast DNS (RFC 1035, 6762, 6763) that two Macs of ours need: one question, and
//! one announcement of four records. Names are written whole; one that points elsewhere in the
//! packet can't be read, so none can go round in circles.

use std::net::Ipv4Addr;

use super::{CodeMark, MacId, ReadableName, ShownCode};

/// One Ethernet frame.
pub(super) const LARGEST: usize = 1_472;
/// Records in one packet. Ours have 4.
const MOST_RECORDS: u16 = 16;
/// How long an announcement asks to be believed, in seconds. A goodbye asks for none.
const LIFE: u32 = 120;
/// Below it are the ports of the system's own services.
const FIRST_PORT: u16 = 1_024;

/// `_mrkrabs._tcp.local`, as it travels.
const SERVICE: &[u8] = b"\x08_mrkrabs\x04_tcp\x05local\0";
const LOCAL: &[u8] = b"\x05local\0";

const A: u16 = 1;
const PTR: u16 = 12;
const TXT: u16 = 16;
const SRV: u16 = 33;
const ANY: u16 = 255;
const INTERNET: u16 = 1;
/// The records under this name are all in the packet (RFC 6762, section 10.2).
const ALL_HERE: u16 = 1 << 15;
const IS_ANSWER: u16 = 1 << 15;
const IS_AUTHORITY: u16 = 1 << 10;
/// Operation and error, zero in all of multicast DNS.
const NOT_OURS: u16 = 0x780F;

/// What a Mac says of itself.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Said {
    pub(super) id: MacId,
    pub(super) port: u16,
    pub(super) code: Option<ShownCode>,
}

#[derive(PartialEq, Eq)]
pub(super) enum Heard {
    Question,
    /// With its life in seconds.
    Announcement(Said, u32),
    Goodbye(MacId),
}

pub(super) fn question() -> Vec<u8> {
    let mut packet = header(0, 1, 0);
    packet.extend(SERVICE);
    packet.extend(PTR.to_be_bytes());
    packet.extend(INTERNET.to_be_bytes());
    packet
}

impl Said {
    /// `from` is the address of the interface it goes out on.
    pub(super) fn announcement(&self, from: Ipv4Addr) -> Vec<u8> {
        self.packet(from, LIFE)
    }

    /// Without the name or the code's mark: who has them needs neither to forget this Mac.
    pub(super) fn goodbye(&self, from: Ipv4Addr) -> Vec<u8> {
        let (id, port, code) = (self.id, self.port, None);
        Self { id, port, code }.packet(from, 0)
    }

    fn packet(&self, from: Ipv4Addr, life: u32) -> Vec<u8> {
        let mut label = vec![32];
        label.extend(hex(&self.id.0));
        let instance = [&label, SERVICE].concat();
        let host = [&label, LOCAL].concat();
        let place = [&[0; 4][..], &self.port.to_be_bytes(), &host].concat();
        let own = INTERNET | ALL_HERE;
        let mut packet = header(IS_ANSWER | IS_AUTHORITY, 0, 4);
        for (owner, kind, class, data) in [
            (SERVICE, PTR, INTERNET, &instance[..]),
            (&instance, SRV, own, &place),
            (&instance, TXT, own, &self.text()),
            (&host, A, own, &from.octets()),
        ] {
            packet.extend(owner);
            packet.extend(kind.to_be_bytes());
            packet.extend(class.to_be_bytes());
            packet.extend(life.to_be_bytes());
            packet.extend((data.len() as u16).to_be_bytes());
            packet.extend(data);
        }
        packet
    }

    fn text(&self) -> Vec<u8> {
        let Some(code) = &self.code else {
            return vec![0]; // Empty, as RFC 6763 writes it.
        };
        let mark = [b"code=", &hex(&code.mark.0)[..]].concat();
        let name = [b"name=", code.name.as_str().as_bytes()].concat();
        let mut text = Vec::new();
        for part in [mark, name] {
            text.push(part.len() as u8); // A name has 40 characters at most: 165 bytes with its key.
            text.extend(part);
        }
        text
    }
}

/// `None` for what isn't ours, or can't be read.
pub(super) fn read(packet: &[u8]) -> Option<Heard> {
    if packet.len() > LARGEST {
        return None;
    }
    let mut rest = Reader(packet);
    let (_id, flags) = (rest.u16()?, rest.u16()?);
    let counts = [rest.u16()?, rest.u16()?, rest.u16()?, rest.u16()?];
    let questions = counts[0];
    let all = counts.into_iter().try_fold(0, u16::checked_add)?;
    if flags & NOT_OURS != 0 || all > MOST_RECORDS {
        return None;
    }
    let mut is_asked = false;
    for _ in 0..questions {
        let (name, kind, class) = (rest.name()?, rest.u16()?, rest.u16()?);
        is_asked |= name == SERVICE
            && matches!(kind, PTR | ANY)
            && matches!(class & !ALL_HERE, INTERNET | ANY);
    }
    if flags & IS_ANSWER == 0 {
        return is_asked.then_some(Heard::Question);
    }
    // Whichever section a record is in, it says the same.
    let mut records = Vec::new();
    for _ in 0..all - questions {
        records.push(rest.record()?);
    }
    announced(&records)
}

fn announced(records: &[Record]) -> Option<Heard> {
    let of = |owner: &[u8], kind| {
        let mut all = records.iter();
        all.find(|r| r.owner == owner && r.kind == kind && r.class & !ALL_HERE == INTERNET)
    };
    let pointer = of(SERVICE, PTR)?;
    let instance = pointer.data;
    let label = instance.strip_suffix(SERVICE)?.strip_prefix(&[32])?;
    let id = MacId(from_hex(label)?);
    if pointer.life == 0 {
        return Some(Heard::Goodbye(id));
    }
    let mut place = Reader(of(instance, SRV)?.data);
    let (_priority, _weight, port) = (place.u16()?, place.u16()?, place.u16()?);
    if port < FIRST_PORT {
        return None;
    }
    let code = shown_code(of(instance, TXT)?.data)?;
    Some(Heard::Announcement(Said { id, port, code }, pointer.life))
}

/// The code in a TXT record, if there is one. `None` when it can't be shown.
fn shown_code(text: &[u8]) -> Option<Option<ShownCode>> {
    let (mut mark, mut name) = (None, None);
    let mut rest = Reader(text);
    while !rest.0.is_empty() {
        let len = rest.u8()?;
        let part = rest.take(len.into())?;
        // The first one counts (RFC 6763, section 6.4).
        if let Some(value) = part.strip_prefix(b"code=") {
            mark = mark.or(Some(value));
        } else if let Some(value) = part.strip_prefix(b"name=") {
            name = name.or(Some(value));
        }
    }
    let Some(mark) = mark else {
        return Some(None);
    };
    let mark = CodeMark(from_hex(mark)?);
    let name = ReadableName::new(std::str::from_utf8(name?).ok()?)?;
    Some(Some(ShownCode { name, mark }))
}

fn header(flags: u16, questions: u16, answers: u16) -> Vec<u8> {
    let all = [0, flags, questions, answers, 0, 0];
    all.into_iter().flat_map(u16::to_be_bytes).collect()
}

fn hex(bytes: &[u8]) -> Vec<u8> {
    let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    digits
        .map(|digit| b"0123456789abcdef"[usize::from(digit)])
        .collect()
}

fn from_hex<const N: usize>(text: &[u8]) -> Option<[u8; N]> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    if text.len() != N * 2 {
        return None;
    }
    let mut bytes = [0; N];
    for (byte, pair) in bytes.iter_mut().zip(text.as_chunks::<2>().0) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(bytes)
}

struct Record<'a> {
    owner: &'a [u8],
    kind: u16,
    class: u16,
    life: u32,
    data: &'a [u8],
}

/// What is left to read.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    /// The bytes of a name, its final zero included.
    fn name(&mut self) -> Option<&'a [u8]> {
        let start = self.0;
        loop {
            match self.u8()? {
                0 => return start.get(..start.len() - self.0.len()),
                // From 64 up it isn't a length, but where to go on reading.
                len @ 1..64 => self.take(len.into())?,
                _ => return None,
            };
        }
    }

    fn record(&mut self) -> Option<Record<'a>> {
        let owner = self.name()?;
        let (kind, class, life) = (self.u16()?, self.u16()?, self.u32()?);
        let len = self.u16()?;
        let data = self.take(len.into())?;
        Some(Record {
            owner,
            kind,
            class,
            life,
            data,
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const FROM: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 5);

    fn said(id: [u8; 16], port: u16, code: Option<(&str, [u8; 4])>) -> Said {
        let code = code.map(|(name, mark)| ShownCode {
            name: ReadableName::new(name).unwrap(),
            mark: CodeMark(mark),
        });
        let id = MacId(id);
        Said { id, port, code }
    }

    fn showing() -> Said {
        said([0xA7; 16], 50_000, Some(("Mac de Ana", [1, 2, 3, 0xFF])))
    }

    proptest! {
        #[test]
        fn what_is_said_is_heard(id: [u8; 16], port in FIRST_PORT.., mark: [u8; 4],
                                 name in ".{0,80}", is_showing: bool) {
            let code = is_showing && ReadableName::new(&name).is_some();
            let said = said(id, port, code.then_some((&name[..], mark)));
            let packet = said.announcement(FROM);
            prop_assert!(packet.len() < 600);
            prop_assert!(read(&packet) == Some(Heard::Announcement(said.clone(), LIFE)));
            prop_assert!(read(&said.goodbye(FROM)) == Some(Heard::Goodbye(said.id)));
        }

        #[test]
        fn no_bytes_make_it_panic(bytes in proptest::collection::vec(any::<u8>(), 0..1_600)) {
            let _ = read(&bytes);
        }

        /// Close to a good one, so that the changes get past the header.
        #[test]
        fn nor_a_good_packet_that_was_changed_and_cut(
            changes in proptest::collection::vec((any::<proptest::sample::Index>(), any::<u8>()), 0..6),
            len in any::<proptest::sample::Index>(),
        ) {
            let mut packet = showing().announcement(FROM);
            for (place, byte) in changes {
                let place = place.index(packet.len());
                packet[place] = byte;
            }
            let _ = read(&packet[..len.index(packet.len() + 1)]);
        }
    }

    #[test]
    fn a_cut_packet_is_never_an_announcement() {
        let packet = showing().announcement(FROM);
        for len in 0..packet.len() {
            assert!(read(&packet[..len]).is_none(), "{len}");
        }
    }

    #[test]
    fn a_question_for_something_else_is_not_ours() {
        assert!(read(&question()) == Some(Heard::Question));
        let mut other = question();
        other[14] = b'x';
        assert!(read(&other).is_none());
        let mut address = question();
        let kind = address.len() - 3;
        address[kind] = A as u8;
        assert!(read(&address).is_none());
        // More than one question at once, and ours is the last.
        let mut both = header(0, 2, 0);
        both.extend(&other[12..]);
        both.extend(&question()[12..]);
        assert!(read(&both) == Some(Heard::Question));
    }

    #[test]
    fn a_name_that_points_elsewhere_is_not_followed() {
        let mut to_itself = header(0, 1, 0);
        to_itself.extend([192, 12, 0, 12, 0, 1]);
        assert!(read(&to_itself).is_none());
    }

    #[test]
    fn too_many_records_or_too_large_a_packet_are_not_read() {
        let more = |records: u16, size: usize| {
            let mut packet = showing().announcement(FROM);
            packet[6..8].copy_from_slice(&records.to_be_bytes());
            for _ in 4..records {
                packet.extend([0, 0, 1, 0, 1, 0, 0, 0, 9, 0, 0]);
            }
            packet.resize(size.max(packet.len()), 0);
            read(&packet).is_some()
        };
        assert!(more(16, 0) && !more(17, 0));
        assert!(more(4, 1_472) && !more(4, 1_473));
    }

    #[test]
    fn low_ports_are_not_believed() {
        for (port, is_believed) in [(0, false), (22, false), (1_023, false), (1_024, true)] {
            let packet = said([1; 16], port, None).announcement(FROM);
            assert_eq!(read(&packet).is_some(), is_believed, "{port}");
        }
    }

    #[test]
    fn both_keys_make_a_code_and_unknown_ones_are_for_later_versions() {
        let text = |parts: &[&str]| {
            let long = |part: &&str| [&[part.len() as u8], part.as_bytes()].concat();
            shown_code(&parts.iter().flat_map(long).collect::<Vec<_>>())
        };
        let ana = showing().code;
        assert!(text(&["name=Mac de Ana", "v=2", "code=010203ff"]) == Some(ana.clone()));
        assert!(text(&["code=010203ff", "name=Mac de Ana", "name=Otro"]) == Some(ana));
        assert!(text(&["v=2", "name=Mac de Ana"]) == Some(None));
        for bad in ["code=010203f", "code=010203FF", "code=010203fg", "code="] {
            assert!(text(&[bad, "name=Mac de Ana"]).is_none(), "{bad}");
        }
        assert!(text(&["code=010203ff"]).is_none(), "no name");
        assert!(
            text(&["code=010203ff", "name= "]).is_none(),
            "an empty name"
        );
        assert!(
            shown_code(&[9, b'c']).is_none(),
            "it says more than there is"
        );
    }
}
