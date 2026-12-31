//! What goes in one batch.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::wire::{Group, Payload, Row};
use crate::{Batch, Hlc, MAX_BATCH_BYTES, MAX_BATCH_ROWS, Position, Stamp, SyncError};

/// A batch being filled: the catalogue, then the groups from the one with the oldest change the
/// peer lacks, until one doesn't fit; the rest is only counted.
pub struct Filling {
    payload: Payload,
    /// Most rows in the groups added. The first one goes in whatever this says.
    max_rows: usize,
    /// Rows of the catalogue and of the groups beside it.
    base_rows: usize,
    group_rows: usize,
    is_first: bool,
    /// Bytes besides the groups added and the reach.
    base_bytes: usize,
    /// Bytes of the catalogue and of the groups beside it.
    catalogue_bytes: usize,
    /// Bytes of the groups added, with the commas before them.
    group_bytes: usize,
    sent: Vec<Stamp>,
    /// The last change sent of each device.
    last_sent: Position,
    /// The first change left out of each device.
    first_left: BTreeMap<String, Hlc>,
    remaining: u64,
}

impl Filling {
    /// The catalogue of `payload` is every household, member, account and category row the peer
    /// lacks something of; its groups, those that can't be applied before or after one of these
    /// rows. `lacks` are the changes in both. They are never cut, so a group's account and category
    /// are always there: over the caps they are `TooLarge`, named by the household. `max_rows` can
    /// only lower the cap.
    pub fn new(payload: Payload, lacks: &[Stamp], max_rows: usize) -> Result<Self, SyncError> {
        let mut last_sent = Position::default();
        last_sent.raise_to(lacks);
        let empty = 2 * json_len(&[(); 0])?;
        let base_bytes = json_len(&payload)? - json_len(&payload.to)?;
        let base_rows = payload.rows().count();
        let bytes = base_bytes + json_len(&last_sent)?;
        if base_rows > MAX_BATCH_ROWS || bytes > MAX_BATCH_BYTES {
            return Err(SyncError::TooLarge {
                id: payload.household,
                bytes: bytes as u64,
            });
        }
        Ok(Self {
            catalogue_bytes: json_len(&payload.catalogue)? + json_len(&payload.groups)? - empty,
            base_bytes,
            base_rows,
            payload,
            max_rows,
            group_rows: 0,
            is_first: true,
            group_bytes: 0,
            sent: lacks.to_vec(),
            last_sent,
            first_left: BTreeMap::new(),
            remaining: 0,
        })
    }

    /// Adds groups that go together or not at all, and the catalogue rows they `names` that are not
    /// in the batch yet; `lacks` are the groups' changes the peer doesn't have. An error names them
    /// `id`, or the household when it is the catalogue that leaves them no room.
    /// `false` when they don't fit: the caller tells [`Self::leave`] of them and of all after them.
    pub fn add(
        &mut self,
        id: &str,
        groups: Vec<Group>,
        mut names: Vec<Row>,
        lacks: &[Stamp],
    ) -> Result<bool, SyncError> {
        let is_in = |r: &Row| {
            let mut catalogue = self.payload.catalogue.iter();
            catalogue.any(|c| c.table == r.table && c.id == r.id)
        };
        names.retain(|r| !is_in(r));
        let rows = self.group_rows + groups.iter().map(|g| g.rows.len()).sum::<usize>();
        let mut group_bytes = self.group_bytes;
        for (i, group) in groups.iter().enumerate() {
            let is_first = i == 0 && self.payload.groups.is_empty();
            group_bytes += usize::from(!is_first) + json_len(group)?;
        }
        // Each with a comma, needed or not: only the first of all has none before it.
        let mut name_bytes = 0;
        for row in &names {
            name_bytes += json_len(row)? + 1;
        }
        // The reach at its longest, as if nothing were left out: a batch never comes out larger.
        let mut last_sent = self.last_sent.clone();
        last_sent.raise_to(lacks);
        let bytes = self.base_bytes + name_bytes + json_len(&last_sent)? + group_bytes;

        let fits =
            self.base_rows + names.len() + rows <= MAX_BATCH_ROWS && bytes <= MAX_BATCH_BYTES;
        if self.is_first && !fits {
            let fits_alone =
                rows <= MAX_BATCH_ROWS && bytes - self.catalogue_bytes <= MAX_BATCH_BYTES;
            let id = if fits_alone {
                &self.payload.household
            } else {
                id
            };
            return Err(SyncError::TooLarge {
                id: id.to_owned(),
                bytes: bytes as u64,
            });
        }
        if !fits || (!self.is_first && rows > self.max_rows) {
            return Ok(false);
        }
        self.base_rows += names.len();
        self.base_bytes += name_bytes;
        self.payload.catalogue.extend(names);
        self.payload.groups.extend(groups);
        self.is_first = false;
        self.group_rows = rows;
        self.group_bytes = group_bytes;
        self.sent.extend_from_slice(lacks);
        self.last_sent = last_sent;
        Ok(true)
    }

    /// Counts a group, or a change of one, that is not in this batch.
    pub fn leave(&mut self, rows: usize, lacks: &[Stamp]) {
        self.remaining += rows as u64;
        for s in lacks {
            let first = self.first_left.entry(s.device.clone()).or_insert(s.hlc);
            *first = s.hlc.min(*first);
        }
    }

    /// The rows added so far.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.payload.rows()
    }

    /// The latest change of `device` in the rows added so far, or that they count as sent.
    /// [`Payload::to`] may be lower, never higher: it stops before the first change left out.
    pub fn last_of(&self, device: &str) -> Option<Hlc> {
        let stamps = self.payload.rows().flat_map(Row::stamps).chain(&self.sent);
        stamps.filter(|s| s.device == device).map(|s| s.hlc).max()
    }

    /// `None` when there is nothing to send.
    pub fn finish(mut self) -> Result<Option<Batch>, SyncError> {
        if self.payload.catalogue.is_empty() && self.payload.groups.is_empty() {
            return Ok(None);
        }
        // Per device, up to the last change sent before the first one left out.
        for s in &self.sent {
            if self.first_left.get(&s.device).is_none_or(|l| s.hlc < *l) {
                self.payload.to.raise(&s.device, s.hlc);
            }
        }
        Ok(Some(Batch {
            bytes: self.payload.encode()?,
            remaining: self.remaining,
        }))
    }
}

fn json_len(content: &impl Serialize) -> Result<usize, SyncError> {
    let bytes = serde_json::to_vec(content).map_err(|_| SyncError::Storage)?;
    Ok(bytes.len())
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;

    use super::*;
    use crate::wire::{FORMAT, Field, Value};

    const SCHEMA: u32 = 11;

    fn stamp(hlc: u64, device: &str) -> Stamp {
        Stamp {
            hlc: Hlc::from_u64(hlc),
            device: device.into(),
        }
    }
    fn position(of: &[(&str, u64)]) -> Position {
        let mut p = Position::default();
        for (device, hlc) in of {
            p.raise(device, Hlc::from_u64(*hlc));
        }
        p
    }
    /// A row per stamp, each with `size` letters.
    fn rows(of: &[Stamp], size: usize) -> Vec<Row> {
        let row = |s: &Stamp| Row {
            table: "posting".into(),
            id: format!("{}-{}", s.device, s.hlc.as_u64()),
            fields: [(
                "memo".to_owned(),
                Field {
                    value: Value::Text("x".repeat(size)),
                    stamp: Some(s.clone()),
                },
            )]
            .into(),
        };
        of.iter().map(row).collect()
    }
    fn group(of: &[Stamp], size: usize) -> Group {
        Group {
            seen: Position::default(),
            rows: rows(of, size),
        }
    }
    fn payload(from: Position, catalogue: Vec<Row>) -> Payload {
        Payload {
            format: FORMAT,
            schema: SCHEMA,
            household: "h1".into(),
            from,
            to: Position::default(),
            held: Position::default(),
            catalogue,
            groups: Vec::new(),
        }
    }
    fn filling(max_rows: usize) -> Filling {
        Filling::new(payload(Position::default(), vec![]), &[], max_rows).unwrap()
    }
    /// Fills one batch from `groups`, in order.
    fn fill(mut f: Filling, groups: &[(Vec<Stamp>, usize)]) -> Result<Option<Batch>, SyncError> {
        let mut is_open = true;
        for (stamps, size) in groups {
            is_open = is_open && f.add("g", vec![group(stamps, *size)], Vec::new(), stamps)?;
            if !is_open {
                f.leave(stamps.len(), stamps);
            }
        }
        f.finish()
    }
    fn read(batch: &Batch) -> Payload {
        Payload::decode(&batch.bytes, SCHEMA).unwrap()
    }
    fn run(device: &str, hlcs: std::ops::Range<u64>) -> Vec<Stamp> {
        hlcs.map(|hlc| stamp(hlc, device)).collect()
    }

    /// The friends a group names go in the catalogue, once, and only with a group that fits.
    #[test]
    fn what_a_group_names_goes_once_and_with_it() {
        let named = |id: &str| Row {
            table: "external_participant".into(),
            id: id.into(),
            fields: BTreeMap::new(),
        };
        let mut f = filling(2);
        for (hlc, friend, fits) in [(1, "f1", true), (2, "f1", true), (3, "f2", false)] {
            let lacks = [stamp(hlc, "a")];
            let added = f.add("g", vec![group(&lacks, 1)], vec![named(friend)], &lacks);
            assert_eq!(added, Ok(fits));
        }
        let sent = read(&f.finish().unwrap().unwrap());
        let ids: Vec<&str> = sent.catalogue.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["f1"]);
    }

    #[test]
    fn groups_go_in_whole_until_the_rows_are_full() {
        let groups = [
            (run("a", 1..401), 1),
            (run("a", 401..801), 1),
            (run("a", 801..1_002), 1),
            (run("a", 1_002..1_003), 1),
        ];
        let batch = fill(filling(MAX_BATCH_ROWS), &groups).unwrap().unwrap();
        // The last one would fit, but it is after one that doesn't.
        assert_eq!(read(&batch).groups.len(), 2);
        assert_eq!(batch.remaining, 202);
        let exact = [groups[0].clone(), (run("a", 401..1_001), 1)];
        let batch = fill(filling(MAX_BATCH_ROWS), &exact).unwrap().unwrap();
        assert_eq!((read(&batch).groups.len(), batch.remaining), (2, 0));
    }

    #[test]
    fn the_catalogue_counts_as_rows_and_goes_in_whole() {
        let names = run("a", 1..601);
        let start = payload(Position::default(), rows(&names, 1));
        let f = Filling::new(start, &names, MAX_BATCH_ROWS).unwrap();
        let groups = [(run("a", 601..1_001), 1), (run("a", 1_001..1_002), 1)];
        let batch = fill(f, &groups).unwrap().unwrap();
        let payload = read(&batch);
        assert_eq!((payload.catalogue.len(), payload.groups.len()), (600, 1));
        assert_eq!(batch.remaining, 1);
    }

    #[test]
    fn a_lower_cap_lets_one_group_in_and_a_higher_one_changes_nothing() {
        let groups = [(run("a", 1..6), 1), (run("a", 6..7), 1)];
        let batch = fill(filling(3), &groups).unwrap().unwrap();
        assert_eq!((read(&batch).groups.len(), batch.remaining), (1, 1));
        let groups = [(run("a", 1..1_001), 1), (run("a", 1_001..1_002), 1)];
        let batch = fill(filling(usize::MAX), &groups).unwrap().unwrap();
        assert_eq!(batch.remaining, 1);
    }

    #[test]
    fn no_batch_passes_the_bytes_and_a_group_fits_to_the_last_one() {
        let one = |size| fill(filling(MAX_BATCH_ROWS), &[(run("a", 1..2), size)]);
        let around = one(0).unwrap().unwrap().bytes.len();
        let batch = one(MAX_BATCH_BYTES - around).unwrap().unwrap();
        assert_eq!(batch.bytes.len(), MAX_BATCH_BYTES);
        let too_large = SyncError::TooLarge {
            id: "g".into(),
            bytes: MAX_BATCH_BYTES as u64 + 1,
        };
        assert_eq!(one(MAX_BATCH_BYTES - around + 1), Err(too_large));
        // The second of two waits for the next batch.
        let half = MAX_BATCH_BYTES / 2;
        let groups = [(run("a", 1..2), half), (run("a", 2..3), half)];
        let batch = fill(filling(MAX_BATCH_ROWS), &groups).unwrap().unwrap();
        assert_eq!((read(&batch).groups.len(), batch.remaining), (1, 1));
    }

    /// They count against the batch's caps, not against `max_rows`, and don't stand for the first
    /// group: the oldest change still goes, or the receipt would not move.
    #[test]
    fn groups_beside_the_catalogue_go_in_whatever_the_rest() {
        let beside = [stamp(8, "a"), stamp(9, "a")];
        let mut start = payload(Position::default(), vec![]);
        start.groups.push(group(&beside, 1));
        let f = Filling::new(start, &beside, 1).unwrap();
        let groups = [(run("a", 1..4), 1), (run("a", 4..5), 1)];
        let batch = fill(f, &groups).unwrap().unwrap();
        let content = read(&batch);
        assert_eq!((content.groups.len(), batch.remaining), (2, 1));
        assert_eq!(content.to, position(&[("a", 3)]));

        let mut start = payload(Position::default(), vec![]);
        start.groups.push(group(&beside, 1));
        let f = Filling::new(start, &beside, MAX_BATCH_ROWS).unwrap();
        let groups = [(run("b", 1..998), 1), (run("b", 998..1_000), 1)];
        let batch = fill(f, &groups).unwrap().unwrap();
        assert_eq!((read(&batch).groups.len(), batch.remaining), (2, 2));
    }

    /// The first ones go in whatever `max_rows` says, and never without each other.
    #[test]
    fn groups_that_go_together_go_in_whole_or_not_at_all() {
        let (one, two) = (run("a", 1..4), run("a", 4..6));
        let both = || vec![group(&one, 1), group(&two, 1)];
        let lacks = run("a", 1..6);
        let mut f = filling(1);
        assert_eq!(f.add("g", both(), vec![], &lacks), Ok(true));
        assert_eq!(read(&f.finish().unwrap().unwrap()).groups.len(), 2);

        let mut f = filling(5);
        let before = run("b", 1..2);
        assert_eq!(
            f.add("f", vec![group(&before, 1)], vec![], &before),
            Ok(true)
        );
        assert_eq!(f.add("g", both(), vec![], &lacks), Ok(false));
        f.leave(5, &lacks);
        let batch = f.finish().unwrap().unwrap();
        assert_eq!((read(&batch).groups.len(), batch.remaining), (1, 5));

        let large = vec![
            group(&run("a", 1..1_000), 1),
            group(&run("a", 1_000..1_002), 1),
        ];
        let refused = filling(MAX_BATCH_ROWS).add("g", large, vec![], &lacks);
        assert!(matches!(refused, Err(SyncError::TooLarge { id, .. }) if id == "g"));
    }

    /// To the last byte, with the comma between them.
    #[test]
    fn groups_that_go_together_count_every_byte() {
        let with = |size: usize| {
            let (one, two) = ([stamp(1, "a")], [stamp(2, "a")]);
            let mut f = filling(MAX_BATCH_ROWS);
            let both = vec![group(&one, 0), group(&two, size)];
            f.add("g", both, vec![], &[one, two].concat())?;
            f.finish()
        };
        let around = with(0).unwrap().unwrap().bytes.len();
        let batch = with(MAX_BATCH_BYTES - around).unwrap().unwrap();
        assert_eq!(batch.bytes.len(), MAX_BATCH_BYTES);
        let refused = with(MAX_BATCH_BYTES - around + 1);
        assert!(matches!(refused, Err(SyncError::TooLarge { .. })));
    }

    #[test]
    fn a_group_with_too_many_rows_is_named() {
        let groups = [(run("a", 1..1_002), 0)];
        let refused = fill(filling(MAX_BATCH_ROWS), &groups);
        assert!(
            matches!(&refused, Err(SyncError::TooLarge { id, bytes })
                if id == "g" && *bytes < MAX_BATCH_BYTES as u64),
            "{refused:?}"
        );
    }

    /// They are never cut, so no small group is to blame for their size.
    #[test]
    fn a_catalogue_over_the_caps_is_named_and_not_the_group_after_it() {
        let named = |refused: Result<Option<Batch>, SyncError>, over_the_bytes: bool| {
            let Err(SyncError::TooLarge { id, bytes }) = refused else {
                panic!("{refused:?}");
            };
            assert_eq!(id, "h1");
            assert_eq!(bytes > MAX_BATCH_BYTES as u64, over_the_bytes);
        };
        let start = |count: u64, size: usize| {
            let names = run("a", 1..count + 1);
            let start = payload(Position::default(), rows(&names, size));
            Filling::new(start, &names, MAX_BATCH_ROWS)
        };
        let too_many = MAX_BATCH_ROWS as u64 + 1;
        named(start(too_many, 1).and_then(Filling::finish), false);
        named(start(1, MAX_BATCH_BYTES).and_then(Filling::finish), true);
        let small = [(run("a", 2_000..2_002), 1)];
        named(start(too_many, 1).and_then(|f| fill(f, &small)), false);
        named(start(too_many - 2, 1).and_then(|f| fill(f, &small)), false);
        // Both have a part in it, and the group would not fit by itself either.
        let large = [(run("a", 2_000..3_001), 1)];
        let refused = start(1, 1).and_then(|f| fill(f, &large));
        assert!(matches!(refused, Err(SyncError::TooLarge { id, .. }) if id == "g"));
    }

    #[test]
    fn nothing_to_send_is_no_batch() {
        assert_eq!(filling(MAX_BATCH_ROWS).finish(), Ok(None));
    }

    /// The first group has a change at 1 and one at 9; the second, left out, one at 5.
    #[test]
    fn a_batch_reaches_only_up_to_the_first_change_it_leaves_out() {
        let groups = [
            (vec![stamp(1, "a"), stamp(9, "a"), stamp(2, "b")], 1),
            (vec![stamp(5, "a")], 1),
        ];
        let batch = fill(filling(1), &groups).unwrap().unwrap();
        assert_eq!(read(&batch).to, position(&[("a", 1), ("b", 2)]));
        let batch = fill(filling(9), &groups).unwrap().unwrap();
        assert_eq!(read(&batch).to, position(&[("a", 9), ("b", 2)]));
    }

    #[test]
    fn the_last_change_in_the_rows_counts_also_where_the_batch_doesnt_reach_it() {
        let mut f = filling(1);
        assert_eq!(f.last_of("a"), None);
        let first = [stamp(1, "a"), stamp(9, "a"), stamp(12, "b")];
        assert_eq!(f.add("g", vec![group(&first, 1)], vec![], &first), Ok(true));
        let left = [stamp(5, "a")];
        assert_eq!(f.add("h", vec![group(&left, 1)], vec![], &left), Ok(false));
        f.leave(1, &left);
        assert_eq!(f.last_of("a"), Some(Hlc::from_u64(9)));
        assert_eq!(f.last_of("c"), None);
        let batch = f.finish().unwrap().unwrap();
        assert_eq!(read(&batch).to, position(&[("a", 1), ("b", 12)]));
    }

    proptest! {
        /// However the changes fall in groups, the loop ends and every change gets there.
        #[test]
        fn following_the_receipts_brings_everything(
            owners in prop::collection::vec((0..12_usize, prop::sample::select(vec!["a", "b"])), 1..60),
            max_rows in 1..8_usize,
        ) {
            let mut all: Vec<Vec<Stamp>> = vec![Vec::new(); 12];
            for (i, (group, device)) in owners.iter().enumerate() {
                all[*group].push(stamp(i as u64 + 1, device));
            }
            all.retain(|g| !g.is_empty());
            let mut held = Position::default();
            let mut got = std::collections::BTreeSet::new();
            for round in 0.. {
                // A group with an early and a late change may go twice, but each batch moves the
                // receipt by one change or more.
                prop_assert!(round <= owners.len());
                let mut lacking: Vec<(Vec<Stamp>, usize)> = all
                    .iter()
                    .filter(|g| g.iter().any(|s| !held.holds(s)))
                    .map(|g| (g.iter().filter(|s| !held.holds(s)).cloned().collect(), 1))
                    .collect();
                lacking.sort();
                let f = Filling::new(payload(held.clone(), vec![]), &[], max_rows).unwrap();
                let Some(batch) = fill(f, &lacking).unwrap() else {
                    break;
                };
                let payload = read(&batch);
                prop_assert_eq!(&payload.from, &held);
                got.extend(payload.rows().flat_map(Row::stamps).cloned());
                let before = held.clone();
                for (device, hlc) in payload.to.iter() {
                    held.raise(device, hlc);
                }
                prop_assert_ne!(&held, &before, "the receipt moves");
                // What it says it holds, it got.
                prop_assert!(all.iter().flatten().all(|s| !held.holds(s) || got.contains(s)));
            }
            prop_assert_eq!(got.len(), owners.len());
        }
    }
}
