//! Matching rules of an import under review (REQ-506, REQ-507, REQ-508), through the domain's
//! public functions. The same rules over a database are in `mr-krabs-core`'s `import_matching`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use mrk_domain::CategoryKind;
use mrk_domain::card::CardDays;
use mrk_domain::import_match::{
    AccountFacts, EarlierLine, EarlierUse, EntryType, FileKind, Held, Line, LineMatch,
    MatchCandidate, MatchInput, MatchTarget, NotConvertible, PaidItem, Pending, Proposal,
    RecordedCategory, RecordedCuota, RecordedEntry, RecordedSide, Seen, SheetLabel, TakenBy,
    UnpaidItem, line_identities, match_lines, seen_before,
};
use mrk_domain::recurring::{Date, Expectation};
use mrk_money::{Currency, Money};
use proptest::prelude::*;

const CHECKING: &str = "checking";
const SAVINGS: &str = "savings";
const CARD: &str = "card";
const DOLLARS: &str = "dollars";
const OWED: &str = "owed";

fn day(n: u32) -> Date {
    Date::new(2026, 11, n).unwrap()
}

fn clp(minor: i64) -> Money {
    Money::new(minor, Currency::CLP.code)
}

fn accounts() -> BTreeMap<String, AccountFacts> {
    let facts = |is_card: bool, is_app_owned| AccountFacts {
        is_card,
        card_days: is_card.then(|| CardDays::new(10, 25).unwrap()),
        is_app_owned,
    };
    BTreeMap::from([
        (CHECKING.into(), facts(false, false)),
        (SAVINGS.into(), facts(false, false)),
        (DOLLARS.into(), facts(false, false)),
        (CARD.into(), facts(true, false)),
        (OWED.into(), facts(false, true)),
    ])
}

/// A line of `account`'s file; its id is `{account}-{row}`.
fn line(account: &str, row: i64, date: u32, text: &str, amount: i64) -> Line {
    Line {
        row_id: format!("{account}-{row}"),
        batch_id: format!("{account}-file"),
        row_no: row,
        account_id: account.into(),
        date: day(date),
        amount: clp(amount),
        text: text.into(),
        label: None,
        installment: None,
        has_category: false,
        is_savings: false,
        is_flipped: false,
        seen: None,
        held: None,
    }
}

fn in_workbook(l: Line) -> Line {
    Line {
        batch_id: "book".into(),
        label: Some(SheetLabel {
            part: "expense".into(),
            name: "Luz".into(),
        }),
        ..l
    }
}

/// A row of an earlier import, of November `date`.
fn by(kind: FileKind, date: u32) -> Vec<EarlierUse> {
    vec![EarlierUse {
        kind,
        date: Some(day(date)),
    }]
}

fn entry(id: &str, account: &str, date: u32, text: &str, amount: i64) -> RecordedEntry {
    let kind = if amount < 0 {
        CategoryKind::Expense
    } else {
        CategoryKind::Income
    };
    RecordedEntry {
        id: id.into(),
        date: day(date),
        text: text.into(),
        entry_type: EntryType::Regular,
        sides: vec![side(account, amount)],
        categories: vec![RecordedCategory {
            kind,
            amount: clp(-amount),
        }],
        is_shared: false,
        is_reconciled: false,
        paid: None,
    }
}

/// The date due in November that a transaction paid.
fn paid(date: u32, window_days: u32) -> PaidItem {
    PaidItem {
        occurrence_date: day(date),
        window_days,
    }
}

fn side(account: &str, amount: i64) -> RecordedSide {
    RecordedSide {
        account_id: account.into(),
        amount: clp(amount),
        used_by: vec![],
    }
}

fn transfer(id: &str, from: &str, to: &str, date: u32, text: &str, amount: i64) -> RecordedEntry {
    RecordedEntry {
        sides: vec![side(from, -amount), side(to, amount)],
        categories: vec![],
        ..entry(id, from, date, text, -amount)
    }
}

fn run(lines: Vec<Line>, entries: Vec<RecordedEntry>) -> BTreeMap<String, LineMatch> {
    run_with(lines, entries, vec![], vec![])
}

fn run_with(
    lines: Vec<Line>,
    entries: Vec<RecordedEntry>,
    cuotas: Vec<RecordedCuota>,
    items: Vec<UnpaidItem>,
) -> BTreeMap<String, LineMatch> {
    match_lines(&MatchInput {
        lines,
        entries,
        cuotas,
        items,
        accounts: accounts(),
    })
    .into_iter()
    .map(|m| (m.row_id.clone(), m))
    .collect()
}

fn only(l: Line, entries: Vec<RecordedEntry>) -> LineMatch {
    run(vec![l], entries).into_values().next().expect("a match")
}

fn merge(id: &str) -> Option<Proposal> {
    Some(Proposal::Merge {
        entry_id: id.into(),
    })
}

fn choose() -> Option<Proposal> {
    Some(Proposal::Pending(Pending::ChooseMatch))
}

fn create() -> Option<Proposal> {
    Some(Proposal::Create {
        recurring_rule_id: None,
    })
}

fn pays(rule: &str) -> Option<Proposal> {
    Some(Proposal::Create {
        recurring_rule_id: Some(rule.into()),
    })
}

fn known(id: &str) -> Option<Proposal> {
    Some(Proposal::InstallmentKnown {
        installment_id: id.into(),
    })
}

/// A cuota of 5.000 due in November; its id is `{purchase} {number}/{total}`.
fn cuota(purchase: &str, number: u8, total: u8, text: &str) -> RecordedCuota {
    RecordedCuota {
        installment_id: format!("{purchase} {number}/{total}"),
        account_id: CARD.into(),
        amount: clp(5_000),
        number,
        total,
        due_month: "2026-11".into(),
        text: text.into(),
        is_used: false,
    }
}

/// A line of the card's file with a cuota of 5.000, on a date due in November.
fn cuota_line(row: i64, number: u8, total: u8, text: &str) -> Line {
    Line {
        installment: Some((number, total)),
        ..line(CARD, row, 5, text, -5_000)
    }
}

/// An expense of the checking account due on November 10, with no window.
fn item(id: &str, name: &str, expected: Option<Expectation>) -> UnpaidItem {
    UnpaidItem {
        rule_id: id.into(),
        account_id: CHECKING.into(),
        is_income: false,
        currency: Currency::CLP.code,
        due: day(10),
        window_days: 0,
        expected,
        text: name.into(),
    }
}

fn targets(m: &LineMatch) -> Vec<MatchTarget> {
    m.candidates.iter().map(|c| c.target.clone()).collect()
}

fn duplicate(id: &str) -> MatchTarget {
    MatchTarget::Duplicate {
        entry_id: id.into(),
    }
}

fn staged(id: &str) -> MatchTarget {
    MatchTarget::StagedRow { row_id: id.into() }
}

#[test]
fn ac02_the_score_is_fifty_plus_days_plus_shared_words_and_the_rest_is_no_candidate() {
    let shop = |date, text| {
        only(
            line(CHECKING, 1, 10, "COMPRA ALMACÉN INVENTADO", -5_000),
            vec![entry("e", CHECKING, date, text, -5_000)],
        )
    };
    for (date, text, score) in [
        (10, "Almacen inventado", 100),
        (10, "Otra cosa", 80),
        (11, "almacén inventado", 90),
        (9, "Otra cosa", 70),
        (12, "Inventado", 80),
        (8, "Otra cosa", 60),
        // 1 of 3 words: 20 / 3, rounded down.
        (10, "Almacén Norte Grande", 86),
        // "de" and "12" are not words, and nothing is shared.
        (10, "de 12", 80),
        (10, "", 80),
        // A word counts once.
        (10, "Almacén almacén Norte", 90),
    ] {
        let m = shop(date, text);
        assert_eq!(targets(&m), [duplicate("e")], "{date} {text}");
        assert_eq!(m.candidates[0].score, Some(score), "{date} {text}");
    }
    let mut in_dollars = entry("e", CHECKING, 10, "Almacén", -5_000);
    in_dollars.sides[0].amount = Money::new(-5_000, Currency::USD.code);
    let mut opening = entry("e", CHECKING, 10, "Almacén", -5_000);
    opening.entry_type = EntryType::OpeningBalance;
    let mut adjustment = entry("e", CHECKING, 10, "Almacén", -5_000);
    adjustment.entry_type = EntryType::Adjustment;
    for other in [
        entry("e", CHECKING, 13, "Almacén", -5_000),
        entry("e", CHECKING, 7, "Almacén", -5_000),
        entry("e", SAVINGS, 10, "Almacén", -5_000),
        entry("e", CHECKING, 10, "Almacén", 5_000),
        entry("e", CHECKING, 10, "Almacén", -5_001),
        in_dollars,
        opening,
        adjustment,
    ] {
        let m = only(line(CHECKING, 1, 10, "Almacén", -5_000), vec![other]);
        assert_eq!(targets(&m), []);
        assert_eq!(m.proposal, create());
    }
}

#[test]
fn ac03_a_low_score_or_a_tie_leaves_the_choice_to_the_user_best_first() {
    let coffee = || line(CHECKING, 1, 10, "CAFETERÍA CENTRO", -2_000);
    let low = only(coffee(), vec![entry("e", CHECKING, 11, "Té", -2_000)]);
    assert_eq!(
        (low.candidates[0].score, low.proposal),
        (Some(70), choose())
    );
    let edge = only(coffee(), vec![entry("e", CHECKING, 10, "Té", -2_000)]);
    assert_eq!(
        (edge.candidates[0].score, edge.proposal),
        (Some(80), merge("e"))
    );
    // A day apart and 1 of 3 words: just under the limit.
    let under = only(
        line(CHECKING, 1, 10, "CAFETERÍA PLAZA CENTRO", -2_000),
        vec![entry("e", CHECKING, 11, "Cafetería norte grande", -2_000)],
    );
    assert_eq!(
        (under.candidates[0].score, under.proposal),
        (Some(76), choose())
    );
    let two = only(
        coffee(),
        vec![
            entry("far", CHECKING, 12, "Cafetería centro", -2_000),
            entry("near", CHECKING, 10, "Cafetería centro", -2_000),
        ],
    );
    // The best one by far, and nobody else wants it (DEC-524).
    assert_eq!(targets(&two), [duplicate("near"), duplicate("far")]);
    assert_eq!(two.proposal, merge("near"));
    let tie = only(
        coffee(),
        vec![
            entry("before", CHECKING, 9, "Cafetería centro", -2_000),
            entry("after", CHECKING, 11, "Cafetería centro", -2_000),
        ],
    );
    assert_eq!(targets(&tie).len(), 2);
    assert_eq!(tie.proposal, choose());
}

#[test]
fn ac05_identical_lines_of_a_file_have_their_own_identity_whatever_the_order() {
    let bus = |row| line(CHECKING, row, 10, "BUS FICTICIO", -800);
    let first = line_identities(&[bus(1), bus(2)]);
    assert_ne!(first[0], first[1]);
    // One more in the next file, read in another order: the known two keep theirs.
    let next = line_identities(&[bus(7), bus(5), bus(6)]);
    assert_eq!(next[1..], first[..]);
    assert!(!first.contains(&next[0]));
    // Case, accents and spaces are not another line; anything else is.
    let mut same = bus(1);
    same.text = " Bús  ficticio ".into();
    assert_eq!(line_identities(&[same])[0], first[0]);
    let mut other_account = bus(1);
    other_account.account_id = SAVINGS.into();
    let mut cuota = bus(1);
    cuota.installment = Some((1, 3));
    let mut in_dollars = bus(1);
    in_dollars.amount = Money::new(-800, Currency::USD.code);
    // Files that overlap: each numbers its own.
    let mut other_file = bus(3);
    other_file.batch_id = "another file".into();
    let both = line_identities(&[bus(1), other_file]);
    assert_eq!((&both[0], &both[1]), (&first[0], &first[0]));
    for other in [
        other_account,
        in_dollars,
        cuota,
        line(CHECKING, 1, 11, "BUS FICTICIO", -800),
        line(CHECKING, 1, 10, "BUS FICTICIO", -801),
        line(CHECKING, 1, 10, "BUS IMAGINARIO", -800),
    ] {
        assert_ne!(line_identities(&[other])[0], first[0]);
    }
}

#[test]
fn ac06_only_a_line_whose_result_still_exists_is_skipped() {
    use EarlierLine::{Gone, Kept, SkippedByApp, SkippedByUser};
    for (earlier, seen) in [
        (vec![], None),
        (vec![Kept], Some(Seen::Imported)),
        (vec![Gone], None),
        (vec![SkippedByUser], Some(Seen::Skipped)),
        (vec![SkippedByApp], None),
        (vec![Gone, SkippedByUser], Some(Seen::Skipped)),
        (vec![SkippedByUser, Kept], Some(Seen::Imported)),
    ] {
        assert_eq!(seen_before(&earlier), seen);
    }
    let seen = |seen| {
        let l = Line {
            seen,
            ..line(CHECKING, 1, 10, "Almacén", -5_000)
        };
        only(l, vec![entry("e", CHECKING, 10, "Almacén", -5_000)])
    };
    let known = seen(Some(Seen::Imported));
    assert_eq!(
        (targets(&known), known.proposal),
        (vec![], Some(Proposal::Skip))
    );
    assert_eq!(seen(Some(Seen::Skipped)).proposal, merge("e"));
    assert_eq!(seen(None).proposal, merge("e"));
}

#[test]
fn ac07_the_only_best_row_takes_the_transaction_and_a_tie_gives_it_to_neither() {
    let shop = |row, date| line(CHECKING, row, date, "ALMACÉN INVENTADO", -5_000);
    let recorded = || vec![entry("e", CHECKING, 10, "Almacén inventado", -5_000)];
    let m = run(vec![shop(1, 11), shop(2, 10)], recorded());
    assert_eq!(m["checking-2"].proposal, merge("e"));
    assert_eq!(m["checking-1"].proposal, choose());
    let taken = TakenBy::Row("checking-2".into());
    assert_eq!(m["checking-1"].candidates[0].taken, Some(taken));
    assert_eq!(m["checking-2"].candidates[0].taken, None);
    let tie = run(vec![shop(1, 10), shop(2, 10)], recorded());
    for m in tie.values() {
        assert_eq!(
            (m.proposal.clone(), m.candidates[0].taken.clone()),
            (choose(), None)
        );
    }
    // An earlier statement already used it: listed, but not free.
    let mut used = recorded();
    used[0].sides[0].used_by = by(FileKind::Statement, 10);
    let m = only(shop(1, 10), used);
    assert_eq!(m.candidates[0].taken, Some(TakenBy::EarlierImport));
    assert_eq!(m.proposal, choose());
}

#[test]
fn ac08_a_recorded_transfer_matches_one_line_per_account_side() {
    let paid = || transfer("t", CHECKING, CARD, 14, "Pago tarjeta ficticia", 9_000);
    let from = |row| line(CHECKING, row, 14, "PAGO TARJETA FICTICIA", -9_000);
    let to = line(CARD, 1, 15, "PAGO RECIBIDO TARJETA FICTICIA", 9_000);
    let m = run(vec![from(1), to.clone()], vec![paid()]);
    let recorded = MatchTarget::RecordedTransfer {
        entry_id: "t".into(),
    };
    for m in m.values() {
        assert_eq!(targets(m), std::slice::from_ref(&recorded));
        assert_eq!(m.proposal, merge("t"));
    }
    let m = run(vec![from(1), from(2), to.clone()], vec![paid()]);
    assert_eq!(m["checking-1"].proposal, choose());
    assert_eq!(m["checking-2"].proposal, choose());
    // Which of the two it is the other side of is unclear (DEC-530).
    assert_eq!(m["card-1"].proposal, choose());
    // Its account side came from an earlier statement: the card's is still free.
    let mut half = paid();
    let date = half.date;
    half.sides[0].used_by = vec![EarlierUse {
        kind: FileKind::Statement,
        date: Some(date),
    }];
    assert_eq!(only(to, vec![half]).proposal, merge("t"));
}

#[test]
fn ac09_the_two_sides_under_review_propose_the_same_transfer() {
    let m = run(
        vec![
            line(CHECKING, 1, 12, "TRASPASO A AHORRO", -7_000),
            line(SAVINGS, 1, 13, "TRASPASO DESDE CUENTA", 7_000),
        ],
        vec![],
    );
    for (row, account, other) in [
        ("checking-1", SAVINGS, "savings-1"),
        ("savings-1", CHECKING, "checking-1"),
    ] {
        assert_eq!(targets(&m[row]), [staged(other)]);
        assert_eq!(m[row].candidates[0].score, None);
        let expected = Proposal::Transfer {
            account_id: account.into(),
            row_id: other.into(),
        };
        assert_eq!(m[row].proposal, Some(expected));
    }
}

#[test]
fn ac10_several_possible_sides_leave_every_one_to_the_user() {
    let out = |row, date| line(CHECKING, row, date, "TRASPASO", -7_000);
    let into = line(SAVINGS, 1, 12, "TRASPASO", 7_000);
    let m = run(vec![out(1, 12), out(2, 13), into], vec![]);
    assert_eq!(m.len(), 3);
    for m in m.values() {
        assert_eq!(m.proposal, choose(), "{}", m.row_id);
    }
    assert_eq!(
        targets(&m["savings-1"]),
        [staged("checking-1"), staged("checking-2")]
    );
    // A saved expense beside the staged row is one more match.
    let m = run(
        vec![out(1, 12), line(SAVINGS, 1, 12, "TRASPASO", 7_000)],
        vec![entry("e", CHECKING, 12, "Traspaso", -7_000)],
    );
    assert_eq!(m["checking-1"].proposal, choose());
    assert_eq!(m["savings-1"].proposal, choose());
}

#[test]
fn ac11_converting_a_saved_expense_or_income_is_offered_and_never_preselected() {
    let convertible = MatchTarget::Convertible {
        entry_id: "e".into(),
    };
    let expense = only(
        line(SAVINGS, 1, 12, "TRASPASO", 7_000),
        vec![entry("e", CHECKING, 13, "Traspaso", -7_000)],
    );
    let income = only(
        line(CHECKING, 1, 12, "TRASPASO", -7_000),
        vec![entry("e", SAVINGS, 11, "Traspaso", 7_000)],
    );
    for m in [expense, income] {
        assert_eq!(targets(&m), std::slice::from_ref(&convertible));
        assert_eq!((m.candidates[0].score, m.proposal), (None, choose()));
    }
    // What can't be converted is shown with its reason, and the line is never new (DEC-524).
    let mut refund = entry("e", SAVINGS, 12, "Devolución", 7_000);
    refund.categories[0].kind = CategoryKind::Expense;
    let base = || entry("e", SAVINGS, 12, "Abono", 7_000);
    let shared = RecordedEntry {
        is_shared: true,
        ..base()
    };
    // A friend owes all of it: no category is left.
    let owed = RecordedEntry {
        categories: vec![],
        ..shared.clone()
    };
    for (other, reason) in [
        (refund, NotConvertible::Refund),
        (shared.clone(), NotConvertible::Shared),
        (owed, NotConvertible::Shared),
        (
            RecordedEntry {
                entry_type: EntryType::InstallmentPurchase,
                ..base()
            },
            NotConvertible::InstallmentPurchase,
        ),
        (
            RecordedEntry {
                is_reconciled: true,
                ..base()
            },
            NotConvertible::Reconciled,
        ),
        (
            RecordedEntry {
                paid: Some(paid(10, 0)),
                ..base()
            },
            NotConvertible::PaysRecurring,
        ),
        // Several: always the same one is told.
        (
            RecordedEntry {
                is_reconciled: true,
                paid: Some(paid(10, 0)),
                ..shared
            },
            NotConvertible::Shared,
        ),
    ] {
        let m = only(line(CHECKING, 1, 12, "ABONO", -7_000), vec![other]);
        let target = MatchTarget::NotConvertible {
            entry_id: "e".into(),
            reason,
        };
        assert_eq!(targets(&m), [target]);
        assert_eq!((m.candidates[0].score, m.proposal), (None, choose()));
    }
    // One with several categories, which the app can't record, is not one either.
    let mut split = base();
    split.categories = vec![split.categories[0].clone(), split.categories[0].clone()];
    let m = only(line(CHECKING, 1, 12, "ABONO", -7_000), vec![split]);
    assert_eq!(targets(&m), []);
    // A friend paying back is no expense or income: it is not offered.
    let settled = RecordedEntry {
        entry_type: EntryType::Settlement,
        categories: vec![],
        ..base()
    };
    let m = only(line(CHECKING, 1, 12, "ABONO", -7_000), vec![settled]);
    assert_eq!((targets(&m), m.proposal), (vec![], create()));
    // Neither is an income taken back.
    let mut taken_back = entry("e", CHECKING, 12, "Abono", -7_000);
    taken_back.categories[0].kind = CategoryKind::Income;
    let m = only(line(SAVINGS, 1, 12, "ABONO", 7_000), vec![taken_back]);
    assert_eq!(targets(&m), []);
    // Converting it is one row's: another one sees who has it.
    let mut chosen = line(SAVINGS, 1, 12, "TRASPASO", 7_000);
    chosen.held = Some(Held::Entry("e".into()));
    let m = run(
        vec![chosen, line(SAVINGS, 2, 12, "TRASPASO", 7_000)],
        vec![entry("e", CHECKING, 12, "Traspaso", -7_000)],
    );
    let taken = Some(TakenBy::Row("savings-1".into()));
    assert_eq!(m["savings-2"].candidates[0].taken, taken);
}

#[test]
fn ac12_two_currencies_two_days_one_account_or_an_app_account_are_never_paired() {
    let out = || line(CHECKING, 1, 12, "TRASPASO", -7_000);
    let mut dollars = line(DOLLARS, 1, 12, "TRASPASO", 7_000);
    dollars.amount = Money::new(7_000, Currency::USD.code);
    for other in [
        dollars,
        line(SAVINGS, 1, 14, "TRASPASO", 7_000),
        line(CHECKING, 2, 12, "TRASPASO", 7_000),
        line(OWED, 1, 12, "TRASPASO", 7_000),
        line(SAVINGS, 1, 12, "TRASPASO", 7_001),
        line(SAVINGS, 1, 12, "TRASPASO", -7_000),
    ] {
        for m in run(vec![out(), other], vec![]).values() {
            assert_eq!((targets(m), m.proposal.clone()), (vec![], create()));
        }
    }
    let far = entry("e", SAVINGS, 14, "Traspaso", 7_000);
    let kept = entry("e", OWED, 12, "Traspaso", 7_000);
    for e in [far, kept] {
        assert_eq!(targets(&only(out(), vec![e])), []);
    }
}

#[test]
fn ac13_omitting_one_side_leaves_the_other_to_the_user() {
    let mut out = line(CHECKING, 1, 12, "TRASPASO", -7_000);
    out.held = Some(Held::Nothing);
    let m = run(vec![out, line(SAVINGS, 1, 12, "TRASPASO", 7_000)], vec![]);
    assert_eq!(m["checking-1"].proposal, None);
    assert_eq!(m["savings-1"].proposal, choose());
    let taken = Some(TakenBy::Row("checking-1".into()));
    assert_eq!(m["savings-1"].candidates[0].taken, taken);
}

#[test]
fn ac14_a_cuota_is_recognised_by_its_numbers_and_words_only_decide_between_several() {
    let sofa = || cuota("sofa", 2, 6, "Sofá mueblería inventada");
    let twin = || cuota("twin", 2, 6, "Lámpara imaginaria");
    let run = |lines, cuotas| run_with(lines, vec![], cuotas, vec![]);
    let only = |l, cuotas| run(vec![l], cuotas).into_values().next().unwrap();
    // No word in common.
    let m = only(cuota_line(1, 2, 6, "COMERCIO 123"), vec![sofa()]);
    assert_eq!(m.proposal, known("sofa 2/6"));
    let target = MatchTarget::Installment {
        installment_id: "sofa 2/6".into(),
    };
    assert_eq!(targets(&m), [target]);
    // Another amount, number, total or card is another purchase.
    let asks = Some(Proposal::Pending(Pending::ChooseInstallment));
    let mut dearer = cuota_line(1, 2, 6, "SOFÁ MUEBLERÍA");
    dearer.amount = clp(-5_001);
    for l in [
        dearer,
        cuota_line(1, 3, 6, "SOFÁ MUEBLERÍA"),
        cuota_line(1, 2, 7, "SOFÁ MUEBLERÍA"),
    ] {
        assert_eq!(only(l, vec![sofa()]).proposal, asks);
    }
    let mut elsewhere = sofa();
    elsewhere.account_id = "other card".into();
    let m = only(cuota_line(1, 2, 6, "SOFÁ MUEBLERÍA"), vec![elsewhere]);
    assert_eq!(m.proposal, asks);
    // Two purchases with the same numbers: the words decide, or the user does.
    let m = only(cuota_line(1, 2, 6, "SOFÁ"), vec![twin(), sofa()]);
    assert_eq!(m.proposal, known("sofa 2/6"));
    assert_eq!(m.candidates.len(), 2);
    // Those that share a word come first, also when there are more than a row keeps.
    let mut many: Vec<_> = (0..25)
        .map(|i| cuota(&format!("a{i:02}"), 2, 6, "Lámpara"))
        .collect();
    many.push(sofa());
    let m = only(cuota_line(1, 2, 6, "SOFÁ"), many);
    assert_eq!(m.proposal, known("sofa 2/6"));
    let first = MatchTarget::Installment {
        installment_id: "sofa 2/6".into(),
    };
    assert_eq!((m.candidates.len(), &m.candidates[0].target), (20, &first));
    let m = only(cuota_line(1, 2, 6, "COMERCIO"), vec![twin(), sofa()]);
    assert_eq!(m.proposal, choose());
    // One cuota is one line: two that want it, one the user gave away, or one already used.
    let shop = |row| cuota_line(row, 2, 6, "SOFÁ");
    let m = run(vec![shop(1), shop(2)], vec![sofa()]);
    assert_eq!(m["card-1"].proposal, choose());
    assert_eq!(m["card-2"].proposal, choose());
    let mut chosen = shop(1);
    chosen.held = Some(Held::Installment("sofa 2/6".into()));
    let m = run(vec![chosen, shop(2)], vec![sofa()]);
    assert_eq!(m["card-2"].proposal, choose());
    let taken = Some(TakenBy::Row("card-1".into()));
    assert_eq!(m["card-2"].candidates[0].taken, taken);
    let mut used = sofa();
    used.is_used = true;
    let m = only(shop(1), vec![used]);
    assert_eq!(m.proposal, choose());
    assert_eq!(m.candidates[0].taken, Some(TakenBy::EarlierImport));
}

#[test]
fn ac16_a_purchase_picked_up_midway_is_recognised_by_the_cuotas_left() {
    // Bought in 12, recorded from the fourth on as 9: the bank's 5/12 is its second.
    let fridge = |due: &str| RecordedCuota {
        due_month: due.into(),
        ..cuota("fridge", 2, 9, "Refrigerador inventado")
    };
    let proposal = |l, c| {
        let m = run_with(vec![l], vec![], vec![c], vec![]);
        m["card-1"].proposal.clone()
    };
    let asks = Some(Proposal::Pending(Pending::ChooseInstallment));
    // A shared word or the same due month, not neither. The bank dates every cuota on the day of
    // the purchase (DEC-574): bought on 5 November, the fifth is due in March.
    let same_word = cuota_line(1, 5, 12, "REFRIGERADOR 123");
    let other_word = cuota_line(1, 5, 12, "COMERCIO 123");
    assert_eq!(
        proposal(same_word.clone(), fridge("2027-04")),
        known("fridge 2/9")
    );
    assert_eq!(
        proposal(other_word.clone(), fridge("2027-03")),
        known("fridge 2/9")
    );
    assert_eq!(proposal(other_word.clone(), fridge("2026-11")), asks);
    assert_eq!(proposal(other_word.clone(), fridge("2027-04")), asks);
    // After the card closes, the first is due in December and the fifth in April.
    let late = Line {
        date: day(11),
        ..other_word
    };
    assert_eq!(proposal(late.clone(), fridge("2027-03")), asks);
    assert_eq!(proposal(late, fridge("2027-04")), known("fridge 2/9"));
    // Another number of cuotas left, or a purchase recorded with more than the bank says.
    let l = cuota_line(1, 6, 12, "REFRIGERADOR");
    assert_eq!(proposal(l, fridge("2026-11")), asks);
    let l = cuota_line(1, 1, 8, "REFRIGERADOR");
    assert_eq!(
        proposal(l, fridge("2026-11")),
        Some(Proposal::InstallmentPurchase)
    );
}

#[test]
fn ac15_a_cuota_of_an_unknown_purchase_proposes_it_or_asks() {
    let cuota = |account, number, of, amount| Line {
        installment: Some((number, of)),
        ..line(account, 1, 7, "ZAPATERÍA IMAGINARIA", amount)
    };
    let proposal = |l| only(l, vec![]).proposal;
    let asks = Some(Proposal::Pending(Pending::ChooseInstallment));
    assert_eq!(
        proposal(cuota(CARD, 1, 3, -3_000)),
        Some(Proposal::InstallmentPurchase)
    );
    assert_eq!(proposal(cuota(CARD, 2, 3, -3_000)), asks);
    assert_eq!(proposal(cuota(CARD, 4, 12, -3_000)), asks);
    // Numbers that can't be a cuota, or money back.
    assert_eq!(proposal(cuota(CARD, 5, 3, -3_000)), create());
    assert_eq!(proposal(cuota(CARD, 0, 3, -3_000)), create());
    let refund = Line {
        has_category: true,
        ..cuota(CARD, 1, 3, 3_000)
    };
    assert_eq!(proposal(refund), create());
    // Not on a card: the line is like any other.
    assert_eq!(proposal(cuota(CHECKING, 4, 12, -3_000)), create());
    // Already recorded as a plain expense: that comes first (N-523).
    let m = only(
        cuota(CARD, 1, 3, -3_000),
        vec![entry("e", CARD, 7, "Zapatería", -3_000)],
    );
    assert_eq!(m.proposal, merge("e"));
}

#[test]
fn a_line_whose_sign_was_turned_keeps_the_file_s_identity_and_asks_who_paid() {
    let file = line(CARD, 1, 25, "PAGO TC", -9_000);
    let turned = Line {
        amount: clp(9_000),
        is_flipped: true,
        has_category: true,
        ..file.clone()
    };
    assert_eq!(
        line_identities(&[file]),
        line_identities(std::slice::from_ref(&turned))
    );
    // Its category doesn't say that it is a refund (N-541).
    let asks = Some(Proposal::Pending(Pending::AccountMissing));
    assert_eq!(only(turned, vec![]).proposal, asks);
}

#[test]
fn a_line_that_was_brought_back_waits_with_its_matches_and_can_be_the_other_side() {
    let back = Line {
        seen: Some(Seen::Imported),
        held: Some(Held::Undecided),
        ..line(CHECKING, 1, 25, "TRASPASO", -9_000)
    };
    let other = line(SAVINGS, 1, 25, "ABONO", 9_000);
    let entry = entry("e", CHECKING, 25, "Traspaso", -9_000);
    let all = run(vec![back.clone(), other.clone()], vec![entry]);
    let m = &all[&back.row_id];
    assert_eq!(m.proposal, None);
    let targets: Vec<&MatchTarget> = m.candidates.iter().map(|c| &c.target).collect();
    let (entry_id, row_id) = ("e".to_owned(), other.row_id.clone());
    assert_eq!(
        targets,
        [
            &MatchTarget::Duplicate { entry_id },
            &MatchTarget::StagedRow { row_id }
        ]
    );
    let theirs = &all[&other.row_id];
    assert_eq!(
        theirs.proposal,
        Some(Proposal::Pending(Pending::ChooseMatch))
    );
    let row_id = back.row_id;
    let side = theirs.candidates.iter().find(|c| {
        c.target
            == MatchTarget::StagedRow {
                row_id: row_id.clone(),
            }
    });
    assert_eq!(side.expect("the other side").taken, None);
}

/// DEC-549.
#[test]
fn a_card_charge_that_reads_like_the_card_s_payment_asks_which_it_is() {
    let proposal = |l: Line| only(l, vec![]).proposal;
    let charge = |account, text| line(account, 1, 25, text, -9_000);
    let asks = Some(Proposal::Pending(Pending::MaybePayment));
    let new = Some(Proposal::Create {
        recurring_rule_id: None,
    });
    for text in ["Su  pago - GRACIAS", "PAGO TC", "Payment. Thank you!"] {
        assert_eq!(proposal(charge(CARD, text)), asks, "{text}");
        assert_eq!(proposal(charge(CHECKING, text)), new, "{text}");
    }
    for text in ["PAGO NETFLIX", "REPAGO TC", "PAGO TCX", "THANK YOU"] {
        assert_eq!(proposal(charge(CARD, text)), new, "{text}");
    }
    let single = Line {
        installment: Some((1, 1)),
        ..charge(CARD, "PAGO TC")
    };
    assert_eq!(proposal(single), new);
    let recorded = vec![entry("e", CARD, 25, "Pago TC", -9_000)];
    let m = only(charge(CARD, "PAGO TC"), recorded);
    assert_eq!(m.proposal, merge("e"));
}

#[test]
fn ac17_a_card_credit_with_no_match_asks_who_paid_unless_it_has_a_category() {
    let credit = |account, has_category| Line {
        has_category,
        ..line(account, 1, 25, "ABONO RECIBIDO", 9_000)
    };
    let asks = Some(Proposal::Pending(Pending::AccountMissing));
    assert_eq!(only(credit(CARD, false), vec![]).proposal, asks);
    for l in [
        credit(CARD, true),
        credit(CHECKING, false),
        line(CARD, 1, 25, "COMPRA", -9_000),
    ] {
        assert_eq!(only(l, vec![]).proposal, create());
    }
}

#[test]
fn ac18_a_line_that_fits_an_unpaid_item_is_new_and_pays_it() {
    let rent = |e| item("rent", "Arriendo inventado", e);
    let of = |text, amount| line(CHECKING, 1, 10, text, amount);
    let run = |l, entries, items| {
        let m = run_with(vec![l], entries, vec![], items);
        m["checking-1"].clone()
    };
    // The exact amount needs no word in common.
    let exact = Some(Expectation::Exact(400_000));
    let m = run(of("TRANSFERENCIA", -400_000), vec![], vec![rent(exact)]);
    assert_eq!(m.proposal, pays("rent"));
    let target = MatchTarget::Recurring {
        rule_id: "rent".into(),
        occurrence_date: day(10),
    };
    assert_eq!(targets(&m), [target]);
    // An accepted amount does.
    let range = Expectation::Range {
        min: 300_000,
        max: 500_000,
    };
    let about = Expectation::Approximate {
        amount: 400_000,
        tolerance_pct: 10,
    };
    for e in [Some(range), Some(about), None] {
        let m = run(of("PAGO ARRIENDO", -390_000), vec![], vec![rent(e)]);
        assert_eq!(m.proposal, pays("rent"));
        let m = run(of("PAGO", -390_000), vec![], vec![rent(e)]);
        assert_eq!(m.proposal, create());
    }
    // An income pays an income.
    let salary = UnpaidItem {
        is_income: true,
        ..item("salary", "Sueldo", Some(Expectation::Exact(900_000)))
    };
    let m = run(of("ABONO", 900_000), vec![], vec![salary]);
    assert_eq!(m.proposal, pays("salary"));
    // A line that is already recorded never pays (N-508).
    let recorded = entry("e", CHECKING, 10, "Transferencia", -400_000);
    let m = run(
        of("TRANSFERENCIA", -400_000),
        vec![recorded],
        vec![rent(exact)],
    );
    assert_eq!(m.proposal, merge("e"));
    assert_eq!(targets(&m), [duplicate("e")]);
}

#[test]
fn ac19_an_item_is_paid_only_near_its_date_by_one_line_and_only_if_it_is_the_only_one() {
    let exact = Some(Expectation::Exact(400_000));
    let rent = || UnpaidItem {
        window_days: 3,
        ..item("rent", "Arriendo inventado", exact)
    };
    let on = |row, date| line(CHECKING, row, date, "ARRIENDO", -400_000);
    let run = |lines, items| run_with(lines, vec![], vec![], items);
    let proposal = |l: Line, i| run(vec![l], vec![i]).into_values().next().unwrap().proposal;
    // Due on the 10th, with 3 days to pay: from the 8th to the 15th.
    for (date, expected) in [
        (7, create()),
        (8, pays("rent")),
        (15, pays("rent")),
        (16, create()),
    ] {
        assert_eq!(proposal(on(1, date), rent()), expected, "day {date}");
    }
    let mut dollars = rent();
    dollars.currency = Currency::USD.code;
    assert_eq!(proposal(on(1, 10), dollars), create());
    let income = UnpaidItem {
        is_income: true,
        ..rent()
    };
    assert_eq!(proposal(on(1, 10), income), create());
    let l = line(CHECKING, 1, 10, "ARRIENDO", -400_001);
    assert_eq!(proposal(l, rent()), create());
    let l = line(SAVINGS, 1, 10, "ARRIENDO", -400_000);
    assert_eq!(proposal(l, rent()), create());
    // Out of the accepted amounts, also with the word.
    let about = UnpaidItem {
        expected: Some(Expectation::Approximate {
            amount: 300_000,
            tolerance_pct: 10,
        }),
        ..rent()
    };
    assert_eq!(proposal(on(1, 10), about), create());
    // The closest line takes it, on either side; a tie pays nothing.
    let m = run(vec![on(1, 13), on(2, 11)], vec![rent()]);
    assert_eq!(m["checking-1"].proposal, create());
    assert_eq!(m["checking-2"].proposal, pays("rent"));
    let taken = Some(TakenBy::Row("checking-2".into()));
    assert_eq!(m["checking-1"].candidates[0].taken, taken);
    let m = run(vec![on(1, 9), on(2, 11)], vec![rent()]);
    assert_eq!(m["checking-1"].proposal, create());
    assert_eq!(m["checking-2"].proposal, create());
    // The user's choice counts, however far.
    let mut chosen = on(1, 13);
    chosen.held = Some(Held::Recurring("rent".into()));
    let m = run(vec![chosen, on(2, 10)], vec![rent()]);
    assert_eq!(m["checking-2"].proposal, create());
    // Two items fit: the user chooses.
    let garage = UnpaidItem {
        rule_id: "garage".into(),
        ..rent()
    };
    let m = run(vec![on(1, 10)], vec![rent(), garage]);
    assert_eq!(m["checking-1"].proposal, choose());
    assert_eq!(m["checking-1"].candidates.len(), 2);
}

#[test]
fn ac21_what_the_user_chose_is_not_proposed_to_another_row() {
    let shop = |row| line(CHECKING, row, 10, "ALMACÉN INVENTADO", -5_000);
    let recorded = || vec![entry("e", CHECKING, 10, "Almacén inventado", -5_000)];
    // Without the choice this is a tie.
    let mut chosen = shop(1);
    chosen.held = Some(Held::Entry("e".into()));
    let m = run(vec![chosen, shop(2)], recorded());
    assert_eq!(m["checking-1"].proposal, None);
    assert_eq!(m["checking-2"].proposal, choose());
    let taken = Some(TakenBy::Row("checking-1".into()));
    assert_eq!(m["checking-2"].candidates[0].taken, taken);
    // The user left the transaction for this one alone.
    let mut other = shop(1);
    other.held = Some(Held::Nothing);
    assert_eq!(
        run(vec![other, shop(2)], recorded())["checking-2"].proposal,
        merge("e")
    );
    // A transfer chosen on one side is proposed on the other, whatever else fits.
    let mut out = line(CHECKING, 1, 12, "TRASPASO", -7_000);
    out.held = Some(Held::Row("savings-1".into()));
    let second = line(CHECKING, 2, 12, "TRASPASO", -7_000);
    let m = run(
        vec![out, second, line(SAVINGS, 1, 12, "TRASPASO", 7_000)],
        vec![],
    );
    let expected = Proposal::Transfer {
        account_id: CHECKING.into(),
        row_id: "checking-1".into(),
    };
    assert_eq!(m["savings-1"].proposal, Some(expected));
    assert_eq!(m["checking-2"].proposal, choose());
}

/// Account, day, text, amount, and a number that picks a special case.
type Seed = (&'static str, u32, &'static str, i64, u8);

/// Few amounts, days, words and accounts, so that most cases have something to match. Plain
/// values, because the types that hold text have no `Debug`.
fn any_seeds(size: std::ops::Range<usize>) -> impl Strategy<Value = Vec<Seed>> {
    let account = prop::sample::select(vec![CHECKING, SAVINGS, CARD]);
    let amount = prop::sample::select(vec![-100i64, 100, -200, 200]);
    let text = prop::sample::select(vec!["Almacén", "Almacén norte", "Pago", ""]);
    prop::collection::vec((account, 8u32..14, text, amount, 0u8..14), size)
}

fn lines_of(seeds: &[Seed]) -> Vec<Line> {
    let build = |(row, &(account, date, text, amount, extra)): (i64, &Seed)| {
        let mut l = line(account, row, date, text, amount);
        match extra {
            0 if row % 2 == 0 => l.held = Some(Held::Omitted),
            0 => l.held = Some(Held::Nothing),
            1 => l.held = Some(Held::Entry("e1".into())),
            2 => l.seen = Some(Seen::Imported),
            3 | 4 => l.installment = Some((2, 3)),
            5 => l.held = Some(Held::Installment("p0 2/3".into())),
            6 => l.held = Some(Held::Recurring("r0".into())),
            // Another review of the same account.
            8 | 9 => l.batch_id += " again",
            10 => l = in_workbook(l),
            11 => l.is_savings = true,
            _ => {}
        }
        l
    };
    let mut lines: Vec<Line> = (1..).zip(seeds).map(build).collect();
    // The user paired some with a line that can be their other side.
    for (i, seed) in seeds.iter().enumerate().filter(|(_, seed)| seed.4 > 11) {
        let side = lines.iter().find(|o| {
            o.account_id != seed.0
                && o.amount == clp(-seed.3)
                && o.date.days_until(day(seed.1)).abs() < 2
        });
        lines[i].held = side.map(|o| Held::Row(o.row_id.clone()));
    }
    lines
}

fn entries_of(seeds: &[Seed]) -> Vec<RecordedEntry> {
    let build = |(i, &(account, date, text, amount, extra)): (i32, &Seed)| {
        let id = format!("e{i}");
        let e = if extra < 3 && account != SAVINGS {
            transfer(&id, account, SAVINGS, date, text, amount.abs())
        } else {
            entry(&id, account, date, text, amount)
        };
        let mut e = RecordedEntry {
            paid: (extra % 2 == 0).then(|| paid(date, 4)),
            ..e
        };
        e.sides[0].used_by = match extra {
            8 => by(FileKind::Workbook, date),
            9 => by(FileKind::Statement, date),
            _ => vec![],
        };
        e
    };
    (0..).zip(seeds).map(build).collect()
}

/// Purchases in 3 cuotas, or with the last 2 of them.
fn cuotas_of(seeds: &[Seed]) -> Vec<RecordedCuota> {
    let build = |(i, &(_, _, text, amount, extra)): (i32, &Seed)| {
        let (number, total) = if extra < 7 { (2, 3) } else { (1, 2) };
        RecordedCuota {
            amount: clp(amount.abs()),
            ..cuota(&format!("p{i}"), number, total, text)
        }
    };
    (0..).zip(seeds).map(build).collect()
}

fn items_of(seeds: &[Seed]) -> Vec<UnpaidItem> {
    let build = |(i, &(account, date, text, amount, extra)): (i32, &Seed)| UnpaidItem {
        account_id: account.into(),
        is_income: amount > 0,
        due: day(date),
        ..item(
            &format!("r{i}"),
            text,
            (extra < 7).then_some(Expectation::Exact(amount.abs())),
        )
    };
    (0..).zip(seeds).map(build).collect()
}

proptest! {
    #[test]
    fn ac20_the_order_of_rows_and_entries_changes_nothing(
        lines in any_seeds(1..14),
        entries in any_seeds(0..10),
        cuotas in any_seeds(0..4),
        items in any_seeds(0..4),
        seed in any::<u64>(),
    ) {
        let (mut lines, mut entries) = (lines_of(&lines), entries_of(&entries));
        let (mut cuotas, mut items) = (cuotas_of(&cuotas), items_of(&items));
        let expected = run_with(lines.clone(), entries.clone(), cuotas.clone(), items.clone());
        prop_assert_eq!(expected.len(), lines.len());
        // A repeatable shuffle.
        let key = |s: &str| s.bytes().fold(seed, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3).rotate_left(23)
        });
        lines.sort_by_key(|l| key(&l.row_id));
        entries.sort_by_key(|e| key(&e.id));
        cuotas.sort_by_key(|c| key(&c.installment_id));
        items.sort_by_key(|r| key(&r.rule_id));
        prop_assert_eq!(&run_with(lines.clone(), entries.clone(), cuotas, items), &expected);

        // One row per transaction side, cuota and item, and both sides of a transfer agree.
        let by_id: BTreeMap<_, _> = lines.iter().map(|l| (l.row_id.clone(), l)).collect();
        let mut merged = BTreeSet::new();
        let is_paired = |id: &str| lines.iter().any(|l| l.held == Some(Held::Row(id.into())));
        for m in expected.values() {
            let l = by_id[&m.row_id];
            // What the user chose is nobody else's.
            for held in lines.iter().filter_map(|o| Some((o, o.held.as_ref()?))) {
                let is_again = match (held.1, &m.proposal) {
                    (Held::Entry(id), Some(Proposal::Merge { entry_id })) => {
                        id == entry_id
                            && held.0.account_id == l.account_id
                            && held.0.label.is_some() == l.label.is_some()
                    }
                    (Held::Row(id), Some(Proposal::Transfer { row_id, .. })) => id == row_id,
                    (Held::Installment(id), Some(Proposal::InstallmentKnown { installment_id })) => {
                        id == installment_id
                    }
                    (Held::Recurring(id), Some(Proposal::Create { recurring_rule_id: Some(rule) })) => {
                        id == rule
                    }
                    _ => false,
                };
                prop_assert!(!is_again);
            }
            // A row that the user paired from the other side is that transfer. Two choices
            // that contradict each other are left to them.
            let mut holders = lines.iter().filter(|o| o.held == Some(Held::Row(l.row_id.clone())));
            if let (Some(o), None, None, None) = (holders.next(), holders.next(), &l.held, l.seen)
                && !is_paired(&o.row_id)
            {
                prop_assert_eq!(&m.proposal, &transfer_with(&o.account_id, &o.row_id));
            }
            match &m.proposal {
                // Never new while it may be something else.
                Some(
                    Proposal::Create { recurring_rule_id: None } | Proposal::InstallmentPurchase,
                ) => {
                    let is_item = |c: &MatchCandidate| {
                        matches!(c.target, MatchTarget::Recurring { .. })
                    };
                    prop_assert!(m.candidates.iter().all(is_item));
                }
                Some(Proposal::Merge { entry_id }) => {
                    let place = (entry_id.clone(), l.account_id.clone(), l.batch_id.clone());
                    prop_assert!(merged.insert(place));
                    let kind = [FileKind::Statement, FileKind::Workbook][usize::from(l.label.is_some())];
                    let e = entries.iter().find(|e| e.id == *entry_id).unwrap();
                    let mut sides = e.sides.iter().filter(|s| s.account_id == l.account_id);
                    prop_assert!(sides.all(|s| s.used_by.iter().all(|u| u.kind != kind)));
                    // The first one, and by more than any other (DEC-524).
                    let first = &m.candidates[0];
                    let is_it = match &first.target {
                        MatchTarget::Duplicate { entry_id: id }
                        | MatchTarget::RecordedTransfer { entry_id: id } => id == entry_id,
                        _ => false,
                    };
                    prop_assert!(is_it && first.taken.is_none() && first.score >= Some(80));
                    let mut others = m.candidates[1..].iter();
                    // But for a row that the user already joined to something else (F90).
                    let is_elsewhere = |c: &MatchCandidate| match &c.target {
                        MatchTarget::StagedRow { row_id } => {
                            let held = &by_id[row_id].held;
                            let is_said = !matches!(held, Some(Held::Nothing | Held::Omitted));
                            c.taken.is_some() && is_said
                        }
                        _ => false,
                    };
                    let is_less = |c: &MatchCandidate| c.score.is_some() && c.score < first.score;
                    prop_assert!(others.all(|c| is_less(c) || is_elsewhere(c)));
                    // And nobody else of its review scores as much for it.
                    let is_rival = |o: &&LineMatch| {
                        let other = by_id[&o.row_id];
                        o.row_id != m.row_id
                            && (&other.batch_id, &other.account_id) == (&l.batch_id, &l.account_id)
                            && other.held.is_none()
                            && !is_paired(&o.row_id)
                    };
                    for rival in expected.values().filter(is_rival) {
                        let mut same = rival.candidates.iter().filter(|c| c.target == first.target);
                        prop_assert!(same.all(|c| c.score < first.score));
                    }
                }
                Some(Proposal::Transfer { account_id, row_id }) => {
                    prop_assert_eq!(&by_id[row_id].account_id, account_id);
                    let back = Proposal::Transfer {
                        account_id: l.account_id.clone(),
                        row_id: m.row_id.clone(),
                    };
                    let is_theirs = by_id[row_id].held == Some(Held::Row(m.row_id.clone()));
                    prop_assert!(is_theirs || expected[row_id].proposal == Some(back));
                }
                Some(
                    Proposal::InstallmentKnown { installment_id: id }
                    | Proposal::Create { recurring_rule_id: Some(id) },
                ) => {
                    let place = (id.clone(), String::new(), l.batch_id.clone());
                    prop_assert!(merged.insert(place));
                    let taken = m.candidates.iter().any(|c| c.taken.is_some());
                    prop_assert!(!taken || m.candidates.len() > 1);
                }
                _ => {}
            }
        }
    }
}

/// Identical lines and entries, and opposite ones on one account: comparing each with each would
/// be 400 million pairs. Counted against the same number of ordinary ones, not in seconds.
#[test]
fn ac23_a_file_of_identical_lines_costs_about_as_much_as_any_other() {
    const N: i64 = 20_000;
    let build = |same: bool, to_savings: bool| {
        let lines = (0..N).map(|i| {
            let amount = if same { 5_000 } else { 5_000 + i };
            let sign = if i % 2 == 0 { -1 } else { 1 };
            line(CHECKING, i, 10, "BUS FICTICIO", sign * amount)
        });
        let entries = (0..N).map(|i| {
            let amount = if same { 5_000 } else { 5_000 + i };
            let id = format!("e{i:05}");
            if to_savings {
                transfer(&id, CHECKING, SAVINGS, 10, "Bus ficticio", amount)
            } else {
                entry(&id, CHECKING, 10, "Bus ficticio", -amount)
            }
        });
        MatchInput {
            lines: lines.collect(),
            entries: entries.collect(),
            cuotas: vec![],
            items: vec![],
            accounts: accounts(),
        }
    };
    let time = |input: &MatchInput| {
        let started = Instant::now();
        let out = match_lines(input);
        (started.elapsed(), out)
    };
    let (ordinary, _) = time(&build(false, false));
    for to_savings in [false, true] {
        let (hostile, out) = time(&build(true, to_savings));
        let most = out.iter().map(|m| m.candidates.len()).max();
        assert_eq!(most, Some(20));
        assert!(hostile < ordinary * 30, "{hostile:?} against {ordinary:?}");
    }
    // 20 equal transfers a day, each with its line: every one of them is asked for (F91).
    let mut spread = build(false, true);
    let place = |i: i64| {
        let date = day(1 + u32::try_from(i / 20 % 28).unwrap());
        (5_000 + i / 560, date)
    };
    for (i, l) in (0..).zip(&mut spread.lines) {
        let (amount, date) = place(i);
        (l.amount, l.date) = (clp(-amount), date);
    }
    for (i, e) in (0..).zip(&mut spread.entries) {
        let (amount, date) = place(i);
        e.date = date;
        (e.sides[0].amount, e.sides[1].amount) = (clp(-amount), clp(amount));
    }
    let (hostile, out) = time(&spread);
    assert!(out.iter().all(|m| m.candidates.len() == 20));
    assert!(hostile < ordinary * 30, "{hostile:?} against {ordinary:?}");
    // Cuotas of 72, the first or a late one, each with thousands of expenses that could be its purchase.
    let mut cuotas = build(true, false);
    for l in &mut cuotas.lines {
        (l.account_id, l.amount) = (CARD.into(), clp(-5_000));
    }
    for (i, e) in (0..).zip(&mut cuotas.entries) {
        e.date = day(8 + u32::try_from(i % 5).unwrap());
        e.sides[0] = side(CARD, -360_072 + i % 145);
    }
    for number in [1, 71] {
        for l in &mut cuotas.lines {
            l.installment = Some((number, 72));
        }
        let (hostile, out) = time(&cuotas);
        assert!(
            out.iter()
                .all(|m| m.candidates.len() == 20 && m.proposal == choose())
        );
        assert!(hostile < ordinary * 30, "{hostile:?} against {ordinary:?}");
    }
}

#[test]
fn ac24_debug_output_has_no_text_or_amount() {
    let m = only(
        line(CHECKING, 1, 10, "ALMACÉN SECRETO", -987_654),
        vec![entry("e", CHECKING, 10, "Almacén secreto", -987_654)],
    );
    let shown = format!("{m:?}").to_lowercase();
    assert!(shown.contains("merge"));
    assert!(
        !shown.contains("secreto") && !shown.contains("987654"),
        "{shown}"
    );
}

fn traspaso(account: &str, row: i64, date: u32, amount: i64) -> Line {
    line(account, row, date, "TRASPASO", amount)
}

fn transfer_with(account: &str, row: &str) -> Option<Proposal> {
    Some(Proposal::Transfer {
        account_id: account.into(),
        row_id: row.into(),
    })
}

#[test]
fn f1_a_transfer_the_user_chose_wins_over_a_recorded_one_on_the_other_side() {
    let mut out = traspaso(CHECKING, 1, 12, -7_000);
    out.held = Some(Held::Row("savings-1".into()));
    let recorded = transfer("t", CHECKING, SAVINGS, 12, "Traspaso", 7_000);
    let m = run(vec![out, traspaso(SAVINGS, 1, 12, 7_000)], vec![recorded]);
    assert_eq!(
        m["savings-1"].proposal,
        transfer_with(CHECKING, "checking-1")
    );
}

#[test]
fn f5_a_recorded_transfer_explains_a_staged_row_only_if_that_row_can_join_it() {
    let recorded = || transfer("t", CHECKING, SAVINGS, 12, "Traspaso", 7_000);
    let into = || traspaso(SAVINGS, 1, 13, 7_000);
    // An earlier statement has its other side, so the new row may be a second transfer.
    let mut half = recorded();
    half.sides[0].used_by = by(FileKind::Statement, 12);
    let m = run(vec![traspaso(CHECKING, 1, 13, -7_000), into()], vec![half]);
    assert_eq!(m["savings-1"].proposal, choose());
    assert!(targets(&m["savings-1"]).contains(&staged("checking-1")));
    // So may it be when the user gave that side to another row.
    let mut holder = traspaso(CHECKING, 2, 12, -7_000);
    holder.held = Some(Held::Entry("t".into()));
    let lines = vec![traspaso(CHECKING, 1, 13, -7_000), holder, into()];
    let m = run(lines, vec![recorded()]);
    assert_eq!(m["savings-1"].proposal, choose());
    assert!(targets(&m["savings-1"]).contains(&staged("checking-1")));
    // A row of a third account is never explained by it.
    let m = run(
        vec![traspaso(CARD, 1, 13, -7_000), into()],
        vec![recorded()],
    );
    assert_eq!(m["savings-1"].proposal, choose());
}

#[test]
fn f6_a_skipped_line_the_user_brought_back_is_a_side_again() {
    let back = |held| Line {
        seen: Some(Seen::Imported),
        held,
        ..traspaso(CHECKING, 1, 12, -7_000)
    };
    let other = |held| {
        let m = run(vec![back(held), traspaso(SAVINGS, 1, 12, 7_000)], vec![]);
        m["savings-1"].proposal.clone()
    };
    assert_eq!(
        other(Some(Held::Row("savings-1".into()))),
        transfer_with(CHECKING, "checking-1")
    );
    assert_eq!(other(Some(Held::Nothing)), choose());
    assert_eq!(other(None), create());
}

#[test]
fn f4_a_line_already_imported_leaves_the_item_to_the_new_one() {
    let weekly = UnpaidItem {
        due: day(9),
        window_days: 3,
        ..item("class", "Clase", Some(Expectation::Exact(400)))
    };
    let pay = |row, date| line(CHECKING, row, date, "CLASE", -400);
    let mut old = pay(1, 7);
    old.seen = Some(Seen::Imported);
    let m = run_with(vec![old, pay(2, 12)], vec![], vec![], vec![weekly]);
    assert_eq!(targets(&m["checking-1"]), []);
    assert_eq!(m["checking-1"].proposal, Some(Proposal::Skip));
    assert_eq!(m["checking-2"].proposal, pays("class"));
}

#[test]
fn f7_what_the_user_chose_is_taken_for_the_rows_of_every_review() {
    let of = |batch: &str, held, l: Line| Line {
        batch_id: batch.into(),
        held,
        ..l
    };
    let shop = |row, date| line(CHECKING, row, date, "ALMACÉN", -800);
    let m = run(
        vec![
            of("a", Some(Held::Entry("e".into())), shop(1, 10)),
            of("b", None, shop(2, 11)),
        ],
        vec![entry("e", CHECKING, 10, "Almacén", -800)],
    );
    assert_eq!(m["checking-2"].proposal, choose());
    let taken = Some(TakenBy::Row("checking-1".into()));
    assert_eq!(m["checking-2"].candidates[0].taken, taken);
    // Each side of a transfer has its own holder.
    let m = run(
        vec![
            of(
                "a",
                Some(Held::Entry("t".into())),
                traspaso(CHECKING, 1, 12, -7_000),
            ),
            of("b", None, traspaso(SAVINGS, 1, 12, 7_000)),
        ],
        vec![transfer("t", CHECKING, SAVINGS, 12, "Traspaso", 7_000)],
    );
    assert_eq!(m["savings-1"].proposal, merge("t"));
    // A cuota and an item.
    let known = Some(Held::Installment("sofa 2/6".into()));
    let m = run_with(
        vec![
            of("a", known, cuota_line(1, 2, 6, "SOFÁ")),
            of("b", None, cuota_line(2, 2, 6, "SOFÁ")),
        ],
        vec![],
        vec![cuota("sofa", 2, 6, "Sofá")],
        vec![],
    );
    assert_eq!(m["card-2"].proposal, choose());
    let rent = item("rent", "Arriendo", Some(Expectation::Exact(400)));
    let on = |row| line(CHECKING, row, 10, "ARRIENDO", -400);
    let m = run_with(
        vec![
            of("a", Some(Held::Recurring("rent".into())), on(1)),
            of("b", None, on(2)),
        ],
        vec![],
        vec![],
        vec![rent],
    );
    assert_eq!(m["checking-2"].proposal, create());
}

#[test]
fn f17_a_line_left_to_the_user_does_not_take_an_item_from_another() {
    let exact = Some(Expectation::Exact(400));
    let rent = item("rent", "Arriendo", exact);
    let garage = UnpaidItem {
        due: day(8),
        ..item("garage", "Bodega", exact)
    };
    let pay = |row, date| line(CHECKING, row, date, "PAGO", -400);
    let m = run_with(
        vec![pay(1, 10), pay(2, 11)],
        vec![],
        vec![],
        vec![rent, garage],
    );
    assert_eq!(m["checking-1"].proposal, choose());
    assert_eq!(m["checking-2"].proposal, pays("rent"));
}

/// N-525: the workbook's label makes it a transfer, so nothing else is offered.
#[test]
fn f10_a_savings_row_is_only_compared_with_what_is_recorded() {
    let saved = || Line {
        is_savings: true,
        ..traspaso(CHECKING, 1, 12, -7_000)
    };
    let recorded = transfer("t", CHECKING, SAVINGS, 12, "Traspaso", 7_000);
    assert_eq!(only(saved(), vec![recorded]).proposal, merge("t"));
    let pot = UnpaidItem {
        due: day(12),
        ..item("pot", "Traspaso", Some(Expectation::Exact(7_000)))
    };
    let m = run_with(
        vec![saved(), traspaso(SAVINGS, 1, 12, 7_000)],
        vec![entry("e", SAVINGS, 12, "Traspaso", 7_000)],
        vec![],
        vec![pot],
    );
    assert_eq!(targets(&m["checking-1"]), []);
    assert_eq!(m["checking-1"].proposal, create());
    // The savings account's own line is not new on its own: the workbook may be about it.
    let m = run(vec![saved(), traspaso(SAVINGS, 1, 12, 7_000)], vec![]);
    assert_eq!(targets(&m["savings-1"]), [staged("checking-1")]);
    assert_eq!(m["savings-1"].proposal, choose());
}

/// DEC-524: a line and a transaction that are each other's best match, whatever else fits.
#[test]
fn ac25_equal_purchases_on_consecutive_days_each_take_their_own() {
    let bus = |row, date| line(CHECKING, row, date, "BUS FICTICIO", -800);
    let saved = |id: &str, date| entry(id, CHECKING, date, "Bus ficticio", -800);
    let recorded = || vec![saved("mon", 9), saved("tue", 10), saved("wed", 11)];
    let m = run(vec![bus(1, 9), bus(2, 10), bus(3, 11)], recorded());
    for (row, id) in [
        ("checking-1", "mon"),
        ("checking-2", "tue"),
        ("checking-3", "wed"),
    ] {
        assert_eq!(m[row].proposal, merge(id), "{row}");
        assert_eq!(m[row].candidates[0].target, duplicate(id));
    }
    // The others are listed with who has them.
    let taken = m["checking-1"].candidates[1].taken.clone();
    assert_eq!(taken, Some(TakenBy::Row("checking-2".into())));
    // Best for the line, but another line is better for it: the line waits.
    let m = run(vec![bus(1, 10), bus(2, 11)], vec![saved("tue", 10)]);
    assert_eq!(m["checking-1"].proposal, merge("tue"));
    assert_eq!(m["checking-2"].proposal, choose());
    // Best for the transaction, but the line has a better one: nobody has the second.
    let m = run(
        vec![bus(1, 10), bus(2, 12)],
        vec![saved("tue", 10), saved("sun", 8)],
    );
    assert_eq!(m["checking-1"].proposal, merge("tue"));
    let second = &m["checking-1"].candidates[1];
    assert_eq!((&second.target, &second.taken), (&duplicate("sun"), &None));
    // So a line that fits it less is not told that it is taken.
    let other = line(CHECKING, 2, 7, "OTRO", -800);
    let m = run(
        vec![bus(1, 10), other],
        vec![saved("tue", 10), saved("sun", 8)],
    );
    assert_eq!(m["checking-1"].proposal, merge("tue"));
    assert_eq!(targets(&m["checking-2"]), [duplicate("sun")]);
    assert_eq!(m["checking-2"].candidates[0].taken, None);
    // Two lines or two transactions that are the same: a tie.
    let m = run(vec![bus(1, 10), bus(2, 10)], recorded());
    assert_eq!(m["checking-1"].proposal, choose());
    assert_eq!(m["checking-2"].proposal, choose());
    let twice = vec![saved("a", 10), saved("b", 10)];
    assert_eq!(only(bus(1, 10), twice).proposal, choose());
    // The best of several, but under 80.
    let weak = |id: &str, date| entry(id, CHECKING, date, "Té", -800);
    let m = only(bus(1, 10), vec![weak("a", 11), weak("b", 12)]);
    assert_eq!(m.proposal, choose());
    // The best one is an earlier statement's: the next one is not clearly it.
    let mut used = recorded();
    used[1].sides[0].used_by = by(FileKind::Statement, 10);
    assert_eq!(only(bus(1, 10), used).proposal, choose());
    // A staged row or a conversion has no score to be better than.
    let mut lines = vec![traspaso(CHECKING, 1, 12, -7_000)];
    lines.push(traspaso(SAVINGS, 1, 12, 7_000));
    let m = run(lines, vec![entry("e", CHECKING, 12, "Traspaso", -7_000)]);
    assert_eq!(m["checking-1"].proposal, choose());
}

/// More equal transactions than a row lists: the best may be one it doesn't.
#[test]
fn ac25_a_list_cut_short_has_no_clear_best() {
    let mut many: Vec<_> = (0..25)
        .map(|i| entry(&format!("a{i:02}"), CHECKING, 11, "Otro", -800))
        .collect();
    many.push(entry("b", CHECKING, 10, "Almacén", -800));
    let shop = || line(CHECKING, 1, 10, "ALMACÉN", -800);
    let m = only(shop(), many.clone());
    assert_eq!(m.candidates[0].target, duplicate("b"));
    assert_eq!(m.proposal, choose());
    // With all of them listed, it is.
    assert_eq!(only(shop(), many.split_off(20)).proposal, merge("b"));
}

/// DEC-525: one cuota of one is an ordinary purchase.
#[test]
fn ac26_a_line_marked_01_01_is_an_ordinary_purchase() {
    let single = || cuota_line(1, 1, 1, "FARMACIA FICTICIA");
    assert_eq!(only(single(), vec![]).proposal, create());
    // It joins a recorded one, also one recorded in a single cuota.
    let saved = entry("e", CARD, 5, "Farmacia ficticia", -5_000);
    let in_one = RecordedEntry {
        entry_type: EntryType::InstallmentPurchase,
        ..saved.clone()
    };
    for e in [saved, in_one] {
        assert_eq!(only(single(), vec![e]).proposal, merge("e"));
    }
    // It is not looked for among the cuotas.
    let m = run_with(
        vec![single()],
        vec![],
        vec![cuota("x", 1, 1, "Farmacia ficticia")],
        vec![],
    );
    assert_eq!(
        (targets(&m["card-1"]), &m["card-1"].proposal),
        (vec![], &create())
    );
    // It can pay a recurring item.
    let gym = UnpaidItem {
        account_id: CARD.into(),
        due: day(5),
        ..item("gym", "Gimnasio", Some(Expectation::Exact(5_000)))
    };
    let m = run_with(vec![single()], vec![], vec![], vec![gym]);
    assert_eq!(m["card-1"].proposal, pays("gym"));
    // The first of two is still a purchase in cuotas.
    let first = only(cuota_line(1, 1, 2, "FARMACIA FICTICIA"), vec![]);
    assert_eq!(first.proposal, Some(Proposal::InstallmentPurchase));
}

/// DEC-525: a payment recorded in Recurrentes and charged days later is not counted twice.
#[test]
fn ac27_a_payment_of_a_recurring_item_can_match_until_2_days_after_its_window() {
    let on = |row, date| line(CHECKING, row, date, "ARRIENDO", -400_000);
    // Due on the 5th, with 3 days to pay: until the 10th, whatever day it was recorded.
    let rent = |date| RecordedEntry {
        paid: Some(paid(5, 3)),
        ..entry("rent", CHECKING, date, "Arriendo", -400_000)
    };
    for (recorded, date, is_found) in [
        (3, 1, true),
        (3, 10, true),
        (3, 11, false),
        (5, 2, false),
        (5, 10, true),
        // Paid late: the 2 days of any other.
        (12, 14, true),
        (12, 15, false),
    ] {
        let m = only(on(1, date), vec![rent(recorded)]);
        let expected = if is_found {
            vec![duplicate("rent")]
        } else {
            vec![]
        };
        assert_eq!(targets(&m), expected, "recorded {recorded}, charged {date}");
    }
    // Further than 2 days the date gives no points, so the user confirms it.
    let m = only(on(1, 6), vec![rent(3)]);
    assert_eq!((m.candidates[0].score, m.proposal), (Some(70), choose()));
    assert_eq!(only(on(1, 5), vec![rent(3)]).proposal, merge("rent"));
    // One that paid nothing keeps its 2 days.
    let other = entry("rent", CHECKING, 3, "Arriendo", -400_000);
    assert_eq!(only(on(1, 6), vec![other]).proposal, create());
    // A nearer line takes it.
    let m = run(vec![on(1, 4), on(2, 8)], vec![rent(3)]);
    assert_eq!(m["checking-1"].proposal, merge("rent"));
    assert_eq!(m["checking-2"].proposal, choose());
    // Nearest first.
    let earlier = RecordedEntry {
        id: "earlier".into(),
        ..rent(2)
    };
    let m = only(on(1, 7), vec![earlier, rent(3)]);
    assert_eq!(targets(&m), [duplicate("rent"), duplicate("earlier")]);
}

#[test]
fn f24_f25_a_staged_side_is_explained_only_by_a_transfer_that_both_can_join() {
    let sides = |out, back| {
        vec![
            traspaso(CHECKING, 1, out, -7_000),
            traspaso(SAVINGS, 1, back, 7_000),
        ]
    };
    let saved = |date, text| transfer("t", CHECKING, SAVINGS, date, text, 7_000);
    let is_listed = |m: &LineMatch, id: &str| targets(m).contains(&staged(id));
    // Too weak to merge, two days away or as a late payment: both sides still see each other.
    let late = RecordedEntry {
        paid: Some(paid(1, 10)),
        ..saved(1, "Ahorro")
    };
    for t in [saved(6, "Ahorro"), late] {
        let m = run(sides(8, 8), vec![t]);
        assert!(is_listed(&m["checking-1"], "savings-1"));
        assert!(is_listed(&m["savings-1"], "checking-1"));
        assert_eq!(m["checking-1"].proposal, choose());
    }
    // The other side is 3 days from the transfer: it can't be explained by it.
    let m = run(sides(12, 13), vec![saved(10, "Traspaso")]);
    assert_eq!(m["checking-1"].proposal, choose());
    assert!(is_listed(&m["checking-1"], "savings-1"));
    // Near enough for both, each joins its side.
    let m = run(sides(11, 12), vec![saved(10, "Traspaso")]);
    assert_eq!(m["checking-1"].proposal, merge("t"));
    assert_eq!(m["savings-1"].proposal, merge("t"));
}

#[test]
fn f26_a_list_of_staged_rows_cut_short_hides_none() {
    let mut lines: Vec<_> = (1..=21).map(|n| traspaso(SAVINGS, n, 10, 7_000)).collect();
    lines.push(traspaso(CHECKING, 1, 10, -7_000));
    let t = transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000);
    let m = run(lines, vec![t]);
    assert_eq!(m["checking-1"].proposal, choose());
}

#[test]
fn f27_f28_a_row_the_user_paired_is_that_transfer_whatever_else_it_fits() {
    let holds = |l: Line, row: &str| Line {
        held: Some(Held::Row(row.into())),
        ..l
    };
    // A workbook's savings row.
    let label = Line {
        is_savings: true,
        ..traspaso(CHECKING, 1, 8, -7_000)
    };
    let back = holds(traspaso(SAVINGS, 1, 8, 7_000), "checking-1");
    let m = run(vec![label, back], vec![]);
    assert_eq!(
        m["checking-1"].proposal,
        transfer_with(SAVINGS, "savings-1")
    );
    assert_eq!(targets(&m["checking-1"]), [staged("savings-1")]);
    // A line with the numbers of a recorded cuota.
    let pay = |row| holds(line(CHECKING, row, 5, "PAGO", 5_000), "card-1");
    let sofa = || vec![cuota("sofa", 2, 6, "Sofá")];
    let l = || cuota_line(1, 2, 6, "SOFÁ");
    let m = run_with(vec![l(), pay(1)], vec![], sofa(), vec![]);
    assert_eq!(m["card-1"].proposal, transfer_with(CHECKING, "checking-1"));
    // Paired with two rows, it is the user's to decide.
    let m = run_with(vec![l(), pay(1), pay(2)], vec![], sofa(), vec![]);
    assert_eq!(m["card-1"].proposal, choose());
    // It leaves the recorded transaction to the next line.
    let bus = |row, date| line(CHECKING, row, date, "BUS", -5_000);
    let back = holds(line(SAVINGS, 1, 9, "ABONO", 5_000), "checking-1");
    let m = run(
        vec![bus(1, 10), bus(2, 11), back],
        vec![entry("e", CHECKING, 10, "Bus", -5_000)],
    );
    assert_eq!(
        m["checking-1"].proposal,
        transfer_with(SAVINGS, "savings-1")
    );
    assert_eq!(m["checking-2"].proposal, merge("e"));
}

#[test]
fn f30_a_payment_an_earlier_statement_used_is_not_a_late_match() {
    let gym = || UnpaidItem {
        window_days: 5,
        ..item("gym", "Gimnasio", Some(Expectation::Exact(9_000)))
    };
    let last_week = |is_used: bool| {
        let mut e = entry("e", CHECKING, 3, "Gimnasio", -9_000);
        e.paid = Some(paid(3, 5));
        if is_used {
            e.sides[0].used_by = by(FileKind::Statement, 3);
        }
        e
    };
    let run = |date, e| {
        let l = line(CHECKING, 1, date, "GIMNASIO", -9_000);
        run_with(vec![l], vec![e], vec![], vec![gym()])["checking-1"].clone()
    };
    assert_eq!(run(10, last_week(true)).proposal, pays("gym"));
    // Not used yet, it may be this line's.
    assert_eq!(run(10, last_week(false)).proposal, choose());
    // Within 2 days it is a duplicate like any other, also when used.
    assert_eq!(run(5, last_week(true)).proposal, choose());
}

/// Q-13 (DEC-526): a bank's line and a workbook's row are two records of one movement.
#[test]
fn f35_a_transaction_matches_one_line_of_each_kind_of_file() {
    let bus = |row| line(CHECKING, row, 10, "BUS", -800);
    let used = |kinds: &[FileKind]| {
        let mut e = entry("e", CHECKING, 10, "Bus", -800);
        e.sides[0].used_by = kinds.iter().flat_map(|k| by(*k, 10)).collect();
        vec![e]
    };
    let (bank, book) = (FileKind::Statement, FileKind::Workbook);
    // Whichever was imported first.
    for (l, own, other) in [(bus(1), bank, book), (in_workbook(bus(1)), book, bank)] {
        assert_eq!(only(l.clone(), used(&[other])).proposal, merge("e"));
        for kinds in [vec![own], vec![own, other]] {
            let m = only(l.clone(), used(&kinds));
            assert_eq!(m.candidates[0].taken, Some(TakenBy::EarlierImport));
            assert_eq!(m.proposal, choose());
        }
    }
    // Both under review: what the user chose for one leaves it to the other kind only.
    let held = Line {
        held: Some(Held::Entry("e".into())),
        ..bus(1)
    };
    let lines = vec![held, bus(2), in_workbook(bus(3))];
    let m = run(lines, used(&[]));
    let holder = Some(TakenBy::Row("checking-1".into()));
    assert_eq!(m["checking-2"].candidates[0].taken, holder);
    assert_eq!(m["checking-3"].proposal, merge("e"));
    // A transfer, on each account side.
    let mut t = transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000);
    t.sides[0].used_by = by(book, 10);
    let from = |row| traspaso(CHECKING, row, 10, -7_000);
    let to = traspaso(SAVINGS, 1, 10, 7_000);
    let side = |l| only(l, vec![t.clone()]).proposal;
    assert_eq!(side(from(1)), merge("t"));
    assert_eq!(side(in_workbook(to)), merge("t"));
    assert_eq!(side(in_workbook(from(1))), choose());
}

/// F41: rules that no test missed when they were taken out.
#[test]
fn f41_a_cuota_or_card_credit_never_pays_an_item() {
    let of = |amount: i64| UnpaidItem {
        account_id: CARD.into(),
        is_income: amount > 0,
        due: day(5),
        ..item("x", "Sofá", Some(Expectation::Exact(5_000)))
    };
    let run = |l: Line| {
        let items = vec![of(l.amount.minor)];
        run_with(vec![l], vec![], vec![], items)["card-1"]
            .proposal
            .clone()
    };
    let asks = |what| Some(Proposal::Pending(what));
    assert_eq!(
        run(cuota_line(1, 4, 12, "SOFÁ")),
        asks(Pending::ChooseInstallment)
    );
    assert_eq!(
        run(cuota_line(1, 1, 3, "SOFÁ")),
        Some(Proposal::InstallmentPurchase)
    );
    assert_eq!(
        run(line(CARD, 1, 5, "SOFÁ", 5_000)),
        asks(Pending::AccountMissing)
    );
}

#[test]
fn f41_a_recurring_transfer_charged_late_is_found_on_both_sides() {
    let t = RecordedEntry {
        paid: Some(paid(5, 3)),
        ..transfer("t", CHECKING, CARD, 3, "Pago tarjeta", 7_000)
    };
    let found = MatchTarget::RecordedTransfer {
        entry_id: "t".into(),
    };
    for l in [
        traspaso(CARD, 1, 9, 7_000),
        traspaso(CHECKING, 1, 9, -7_000),
    ] {
        let m = only(l, vec![t.clone()]);
        assert_eq!((targets(&m), m.proposal), (vec![found.clone()], choose()));
    }
}

#[test]
fn f41_two_cuotas_that_share_a_word_are_left_to_the_user() {
    let twins = vec![cuota("a", 2, 6, "Sofá"), cuota("b", 2, 6, "Sofá")];
    let m = run_with(vec![cuota_line(1, 2, 6, "SOFÁ")], vec![], twins, vec![]);
    assert_eq!(m["card-1"].proposal, choose());
}

#[test]
fn f41_a_row_held_by_the_user_says_by_which() {
    let mut out = traspaso(CHECKING, 1, 12, -7_000);
    out.held = Some(Held::Row("savings-1".into()));
    let lines = vec![
        out,
        traspaso(CHECKING, 2, 12, -7_000),
        traspaso(SAVINGS, 1, 12, 7_000),
    ];
    let m = run(lines, vec![]);
    let holder = Some(TakenBy::Row("checking-1".into()));
    assert_eq!(m["checking-2"].candidates[0].taken, holder);
}

#[test]
fn f41_automatic_proposals_stay_in_their_review() {
    let again = Line {
        batch_id: "again".into(),
        ..line(CHECKING, 2, 10, "BUS", -800)
    };
    let lines = vec![line(CHECKING, 1, 10, "BUS", -800), again];
    let m = run(lines, vec![entry("e", CHECKING, 10, "Bus", -800)]);
    assert_eq!(m["checking-1"].proposal, merge("e"));
    assert_eq!(m["checking-2"].proposal, merge("e"));
}

#[test]
fn f41_seventy_nine_is_not_enough() {
    // 1 day apart: 50 + 20, plus 20 for each word in common out of 11, 5 of them.
    let words = "uno dos tres cuatro cinco";
    let of = |rest: &str| format!("{words} {rest}");
    let l = line(CHECKING, 1, 10, &of("aaa bbb ccc ddd eee fff"), -800);
    let e = entry("e", CHECKING, 11, &of("ggg hhh iii jjj kkk lll"), -800);
    let m = only(l, vec![e]);
    assert_eq!((m.candidates[0].score, m.proposal), (Some(79), choose()));
}

#[test]
fn f41_a_line_that_lost_the_transfer_still_lists_its_other_side() {
    let t = transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000);
    let lines = vec![
        traspaso(CHECKING, 1, 10, -7_000),
        traspaso(CHECKING, 2, 11, -7_000),
        traspaso(SAVINGS, 1, 10, 7_000),
    ];
    let m = run(lines, vec![t]);
    // Another line of its side fits it too: all wait, and see each other (DEC-530).
    for m in m.values() {
        assert_eq!(m.proposal, choose());
    }
    assert!(targets(&m["checking-2"]).contains(&staged("savings-1")));
}

/// N-527: two labels of a workbook with the same day and amount are two lines.
#[test]
fn f34_a_workbook_row_is_known_by_its_label_and_part_of_the_sheet() {
    let row = |row_no, part: &str, name: &str, text: &str| Line {
        label: Some(SheetLabel {
            part: part.into(),
            name: name.into(),
        }),
        ..line(CHECKING, row_no, 10, text, -800)
    };
    let id = |l: Line| line_identities(&[l]).remove(0);
    let power = id(row(1, "expense", "Luz", ""));
    // Read again, with the name written another way.
    assert_eq!(id(row(7, "expense", " LÚZ ", "")), power);
    for other in [
        row(1, "expense", "Agua", ""),
        row(1, "savings", "Luz", ""),
        row(1, "expense", "Luz", "nota"),
        line(CHECKING, 1, 10, "", -800),
        line(CHECKING, 1, 10, "Luz", -800),
    ] {
        assert_ne!(id(other), power);
    }
    // Where the name ends and the text begins is part of it.
    assert_ne!(
        id(row(1, "expense", "a", "b|c")),
        id(row(1, "expense", "a|b", "c"))
    );
    // One left out of the first file doesn't change the number of the other.
    let both = line_identities(&[row(1, "expense", "Agua", ""), row(2, "expense", "Luz", "")]);
    assert_eq!(both[1], power);
}

/// DEC-530: a transfer between own accounts is joined on arrival only if no other one of that
/// amount could be involved.
#[test]
fn f46_equal_transfers_that_could_be_confused_are_left_to_the_user() {
    let t = |id: &str, date| transfer(id, CHECKING, SAVINGS, date, "Traspaso", 7_000);
    let out = |row, date| traspaso(CHECKING, row, date, -7_000);
    let into = |row, date| traspaso(SAVINGS, row, date, 7_000);
    let next = |l: Line| Line {
        batch_id: "next-file".into(),
        ..l
    };
    let all_wait = |lines: Vec<Line>, recorded: Vec<RecordedEntry>| {
        for (row, m) in run(lines, recorded) {
            assert_eq!(m.proposal, choose(), "{row}");
            // Nobody takes it, so nobody is shown as having it.
            assert!(m.candidates.iter().all(|c| c.taken.is_none()), "{row}");
        }
    };
    let four = || vec![out(1, 10), out(2, 11), into(1, 10), into(2, 11)];
    all_wait(four(), vec![t("t", 10)]);
    all_wait(four(), vec![t("t", 10), t("u", 11)]);
    // The first one's line is missing, tied, or in another review.
    all_wait(vec![into(1, 10), into(2, 11), out(1, 11)], vec![t("t", 10)]);
    all_wait(
        vec![into(1, 10), into(2, 10), into(3, 11), out(1, 11)],
        vec![t("t", 10)],
    );
    all_wait(
        vec![into(1, 10), next(into(2, 11)), out(1, 11)],
        vec![t("t", 10)],
    );
    // The same line in two files that overlap.
    all_wait(
        vec![out(1, 10), next(out(2, 10)), into(1, 10)],
        vec![t("t", 10)],
    );
    // The other recorded one goes to another account.
    let card = transfer("c", CHECKING, CARD, 11, "Traspaso", 7_000);
    all_wait(vec![out(1, 10)], vec![t("t", 10), card]);

    // A single one is joined, also when a line comes a day late or an equal one is a week away.
    let week_later = [out(3, 18), into(3, 18)];
    for (from, to) in [(10, 10), (10, 11), (11, 10), (11, 11)] {
        let mut lines = vec![out(1, from), into(1, to)];
        lines.extend(week_later.clone());
        let m = run(lines, vec![t("t", 10), t("u", 18)]);
        for (row, id) in [
            ("checking-1", "t"),
            ("savings-1", "t"),
            ("checking-3", "u"),
            ("savings-3", "u"),
        ] {
            assert_eq!(m[row].proposal, merge(id), "{row} {from} {to}");
        }
    }
    // A bank's line and a workbook's row may tell the same one (DEC-526).
    let book = in_workbook(out(4, 10));
    for m in run(vec![out(1, 10), book, into(1, 10)], vec![t("t", 10)]).values() {
        assert_eq!(m.proposal, merge("t"));
    }
    // One that an earlier import used is no longer in question.
    let mut used = t("u", 11);
    for side in &mut used.sides {
        side.used_by = by(FileKind::Statement, 11);
    }
    for m in run(vec![out(1, 10), into(1, 10)], vec![t("t", 10), used]).values() {
        assert_eq!(m.proposal, merge("t"));
    }
    // Two rows of a workbook are as unclear as two of a bank.
    all_wait(
        vec![out(1, 10), in_workbook(out(4, 10)), in_workbook(out(5, 11))],
        vec![t("t", 10)],
    );
    // Rows that can't be this transfer's: too far, or on a side that an import already used.
    let m = run(vec![out(1, 10), out(2, 13)], vec![t("t", 10), t("u", 14)]);
    assert_eq!(m["checking-1"].proposal, merge("t"));
    assert_eq!(m["checking-2"].proposal, merge("u"));
    let mut half = t("t", 11);
    half.sides[1].used_by = by(FileKind::Statement, 11);
    let m = run(vec![out(1, 10), into(1, 12), into(2, 13)], vec![half]);
    assert_eq!(m["checking-1"].proposal, merge("t"));
    // Once the user says what one of the two is, the other is clear.
    let held = |held: Held, l: Line| Line {
        held: Some(held),
        ..l
    };
    let paired = [
        held(Held::Row("savings-2".into()), out(2, 11)),
        held(Held::Row("checking-2".into()), into(2, 11)),
    ];
    let half_paired = [paired[0].clone(), into(2, 11)];
    let joined = [out(2, 11), into(2, 11)].map(|l| held(Held::Entry("u".into()), l));
    for (second, recorded) in [
        (paired, vec![t("t", 10)]),
        (half_paired, vec![t("t", 10)]),
        (joined, vec![t("t", 10), t("u", 11)]),
    ] {
        let mut lines = vec![out(1, 10), into(1, 10)];
        lines.extend(second);
        let m = run(lines, recorded);
        assert_eq!(m["checking-1"].proposal, merge("t"));
        assert_eq!(m["savings-1"].proposal, merge("t"));
    }
}

/// DEC-532: a row left out, or said to be new, doesn't say which of two equal transfers it was.
#[test]
fn f77_leaving_out_one_of_two_equal_transfers_leaves_the_other_to_the_user() {
    let left_out = |l: Line| Line {
        held: Some(Held::Nothing),
        ..l
    };
    let out = |row, date| traspaso(CHECKING, row, date, -7_000);
    let into = |row, date| traspaso(SAVINGS, row, date, 7_000);
    let t = || vec![transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000)];
    let first = [out(1, 10), into(1, 10)];
    let second = [out(2, 11), into(2, 11)];
    for (omitted, open) in [(&first, &second), (&second, &first)] {
        let mut lines = open.to_vec();
        lines.extend(omitted.clone().map(left_out));
        let m = run(lines, t());
        for l in open {
            assert_eq!(m[&l.row_id].proposal, choose(), "{}", l.row_id);
        }
    }
    // A single one whose other side was left out is still that one.
    let m = run(vec![out(1, 10), left_out(into(1, 10))], t());
    assert_eq!(m["checking-1"].proposal, merge("t"));
}

/// DEC-504, DEC-532: the two sides of a transfer are at most a day apart.
#[test]
fn f78_sides_too_far_apart_are_not_joined_to_the_same_transfer() {
    let t = || vec![transfer("t", CHECKING, SAVINGS, 11, "Traspaso", 7_000)];
    let out = |date| traspaso(CHECKING, 1, date, -7_000);
    let into = |date| traspaso(SAVINGS, 2, date, 7_000);
    for (from, to) in [(10, 12), (12, 10), (10, 13)] {
        for m in run(vec![out(from), into(to)], t()).values() {
            assert_eq!(m.proposal, choose(), "{from} {to}");
        }
        // Also when the user already joined one of them.
        let joined = Line {
            held: Some(Held::Entry("t".into())),
            ..out(from)
        };
        let m = run(vec![joined, into(to)], t());
        assert_eq!(m["savings-2"].proposal, choose(), "{from} {to}");
    }
    // A bank's line and a workbook's row each have their own date.
    let m = run(vec![out(10), in_workbook(into(12))], t());
    assert_eq!(m["checking-1"].proposal, merge("t"));
    assert_eq!(m["savings-2"].proposal, merge("t"));
}

/// A payment still open can only be joined by the user, so it puts no other transfer in question.
#[test]
fn f80_a_weekly_transfer_is_joined_every_week() {
    let weekly = |id: &str, date| RecordedEntry {
        paid: Some(paid(date, 6)),
        ..transfer(id, CHECKING, SAVINGS, date, "Traspaso", 7_000)
    };
    let mut lines = vec![];
    for (row, date) in [(1, 1), (2, 8), (3, 15)] {
        lines.push(traspaso(CHECKING, row, date, -7_000));
        lines.push(traspaso(SAVINGS, row, date, 7_000));
    }
    let m = run(
        lines,
        vec![weekly("t1", 1), weekly("t2", 8), weekly("t3", 15)],
    );
    for row in 1..=3 {
        for account in [CHECKING, SAVINGS] {
            let m = &m[&format!("{account}-{row}")];
            assert_eq!(m.proposal, merge(&format!("t{row}")), "{account} {row}");
        }
    }
}

/// With 20 candidates a row's list is cut, but the row still fits the transfer that is missing.
#[test]
fn f82_a_row_with_a_list_cut_short_still_counts_for_every_transfer() {
    let t = |id: &str, date| transfer(id, CHECKING, SAVINGS, date, "Traspaso", 7_000);
    let mut recorded: Vec<_> = (0..20).map(|n| t(&format!("e{n:02}"), 11)).collect();
    recorded.push(t("t", 13));
    let (a, b) = (
        traspaso(CHECKING, 1, 12, -7_000),
        traspaso(CHECKING, 2, 14, -7_000),
    );
    assert_eq!(only(b.clone(), recorded.clone()).proposal, merge("t"));
    let m = run(vec![a, b], recorded);
    assert_eq!(m["checking-2"].proposal, choose());
}

/// Only the line that fits two transfers waits: its other side fits one.
#[test]
fn f85_a_side_that_fits_one_transfer_is_joined_beside_one_that_fits_two() {
    let recorded = vec![
        transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000),
        transfer("u", CHECKING, CARD, 11, "Traspaso", 7_000),
    ];
    let lines = vec![
        traspaso(CHECKING, 1, 10, -7_000),
        traspaso(SAVINGS, 1, 10, 7_000),
    ];
    let m = run(lines, recorded);
    assert_eq!(m["checking-1"].proposal, choose());
    assert_eq!(m["savings-1"].proposal, merge("t"));
}

/// An ordinary purchase keeps its clear best match beside transfers of its amount (DEC-524).
#[test]
fn a_purchase_is_joined_beside_transfers_of_its_amount() {
    let recorded = vec![
        entry("lunch", CHECKING, 9, "Almuerzo", -7_000),
        transfer("t", CHECKING, SAVINGS, 11, "Traspaso", 7_000),
        transfer("u", CHECKING, SAVINGS, 12, "Traspaso", 7_000),
    ];
    let lunch = line(CHECKING, 1, 9, "ALMUERZO", -7_000);
    let m = only(lunch.clone(), recorded.clone());
    assert_eq!(m.proposal, merge("lunch"));
    // Nor does its line put the transfer in question (F81)...
    let sides = [
        traspaso(CHECKING, 2, 11, -7_000),
        traspaso(SAVINGS, 2, 11, 7_000),
    ];
    let mut lines = vec![lunch.clone()];
    lines.extend(sides.clone());
    let m = run(lines.clone(), recorded[..2].to_vec());
    assert_eq!(m["checking-1"].proposal, merge("lunch"));
    assert_eq!(m["checking-2"].proposal, merge("t"));
    assert_eq!(m["savings-2"].proposal, merge("t"));
    // ...unless two lines want the purchase alike.
    lines.push(Line {
        row_id: "checking-3".into(),
        row_no: 3,
        ..lunch
    });
    let m = run(lines, recorded[..2].to_vec());
    for row in ["checking-1", "checking-2", "checking-3", "savings-2"] {
        assert_eq!(m[row].proposal, choose(), "{row}");
    }
}

#[test]
fn f47_each_late_payment_has_its_own_limit_among_other_transactions() {
    let linked = |id: &str, amount, date, item| RecordedEntry {
        paid: Some(item),
        ..entry(id, CHECKING, date, "Cuenta", amount)
    };
    let recorded = || {
        vec![
            linked("rent", -9_000, 3, paid(5, 3)),
            linked("gym", -4_000, 1, paid(1, 1)),
            linked("school", -5_000, 1, paid(1, 20)),
            entry("bread", CHECKING, 10, "Pan", -500),
        ]
    };
    let late = |amount| only(line(CHECKING, 1, 10, "CARGO", amount), recorded());
    let rent = late(-9_000);
    assert_eq!(
        (targets(&rent), rent.proposal),
        (vec![duplicate("rent")], choose())
    );
    assert_eq!(late(-4_000).proposal, create());
    // A nearer one of the same amount that is no longer open doesn't hide it.
    let mut closed = recorded();
    closed.push(linked("water", -9_000, 5, paid(5, 1)));
    let m = only(line(CHECKING, 1, 10, "CARGO", -9_000), closed);
    assert_eq!(targets(&m), [duplicate("rent")]);
    // Nor do as many as a row keeps.
    let mut closed = recorded();
    closed.extend((0..20).map(|n| linked(&format!("w{n:02}"), -9_000, 5, paid(5, 1))));
    let m = only(line(CHECKING, 1, 10, "CARGO", -9_000), closed);
    assert_eq!(targets(&m), [duplicate("rent")]);
    // One the user gave to another row is still shown, as taken.
    let held = Line {
        held: Some(Held::Entry("rent".into())),
        ..line(CHECKING, 2, 3, "CARGO", -9_000)
    };
    let m = run(
        vec![held, line(CHECKING, 1, 10, "CARGO", -9_000)],
        recorded(),
    );
    let holder = Some(TakenBy::Row("checking-2".into()));
    assert_eq!(m["checking-1"].candidates[0].taken, holder);
    assert_eq!(m["checking-1"].proposal, choose());
}

#[test]
fn f48_a_better_score_comes_before_a_nearer_date() {
    let l = line(CHECKING, 1, 10, "CAFETERÍA CENTRO", -800);
    let near = entry("near", CHECKING, 10, "Té", -800);
    let same_words = entry("words", CHECKING, 11, "Cafetería centro", -800);
    let m = only(l, vec![near, same_words]);
    assert_eq!(targets(&m), [duplicate("words"), duplicate("near")]);
    assert_eq!(
        (m.candidates[0].score, m.candidates[1].score),
        (Some(90), Some(80))
    );
    assert_eq!(m.proposal, merge("words"));
}

#[test]
fn f50_a_row_the_user_paired_is_found_among_any_number_of_others() {
    let mut lines: Vec<_> = (1..=20)
        .map(|n| traspaso(CHECKING, n, 10, -7_000))
        .collect();
    lines.push(Line {
        held: Some(Held::Row("savings-1".into())),
        ..traspaso(CHECKING, 21, 11, -7_000)
    });
    lines.push(traspaso(SAVINGS, 1, 10, 7_000));
    let pair = transfer_with(CHECKING, "checking-21");
    let m = run(lines.clone(), vec![]);
    assert_eq!(m["savings-1"].proposal, pair);
    // As many recorded ones fit it too.
    let saved = |n| entry(&format!("e{n:02}"), SAVINGS, 10, "Traspaso", 7_000);
    let m = run(lines.clone(), (0..20).map(saved).collect());
    assert_eq!(m["savings-1"].proposal, pair);
    // It may also be the last of its own day.
    lines[20].date = day(10);
    assert_eq!(run(lines.clone(), vec![])["savings-1"].proposal, pair);
    // A workbook's savings row.
    lines.last_mut().unwrap().is_savings = true;
    assert_eq!(run(lines, vec![])["savings-1"].proposal, pair);
}

#[test]
fn f51_a_line_of_zero_pays_no_item() {
    let fee = item("fee", "Comisión mantención", None);
    let l = |row, date, amount| line(CHECKING, row, date, "COMISION MANTENCION", amount);
    let m = run_with(
        vec![l(1, 10, 0), l(2, 11, -3_000)],
        vec![],
        vec![],
        vec![fee],
    );
    assert_eq!(m["checking-1"].proposal, create());
    assert_eq!(m["checking-2"].proposal, pays("fee"));
}

#[test]
fn f54_a_recognised_cuota_is_nobodys_other_side() {
    let sofa = || vec![cuota("sofa", 2, 6, "Sofá")];
    let deposit = || line(CHECKING, 1, 5, "ABONO", 5_000);
    let m = run_with(
        vec![cuota_line(1, 2, 6, "SOFÁ"), deposit()],
        vec![],
        sofa(),
        vec![],
    );
    assert_eq!(m["card-1"].proposal, known("sofa 2/6"));
    assert_eq!(m["checking-1"].proposal, create());
    // Nor once the user accepted it. Decided as something else, it is a line like any other.
    for (held, expected) in [
        (Held::Installment("sofa 2/6".into()), create()),
        (Held::Nothing, choose()),
    ] {
        let decided = Line {
            held: Some(held),
            ..cuota_line(1, 2, 6, "SOFÁ")
        };
        let m = run_with(vec![decided, deposit()], vec![], sofa(), vec![]);
        assert_eq!(m["checking-1"].proposal, expected);
    }
    // A list cut at 20 may lack the right one, though all in it are cuotas.
    let purchases = (0..20).map(|n| cuota(&format!("p{n:02}"), 2, 6, &format!("Tienda{n:02}")));
    let mut lines: Vec<_> = (0..20)
        .map(|n| cuota_line(n, 2, 6, &format!("TIENDA{n:02}")))
        .collect();
    lines.extend([deposit(), line(SAVINGS, 1, 6, "CARGO", -5_000)]);
    let m = run_with(lines, vec![], purchases.collect(), vec![]);
    assert_eq!(m["card-7"].proposal, known("p07 2/6"));
    assert_eq!(m["checking-1"].proposal, choose());
    // Two lines want it: neither is recognised, so either may be the other side.
    let lines = vec![
        cuota_line(1, 2, 6, "SOFÁ"),
        cuota_line(2, 2, 6, "SOFÁ"),
        deposit(),
    ];
    let m = run_with(lines, vec![], sofa(), vec![]);
    assert_eq!(m["checking-1"].proposal, choose());
}

#[test]
fn f55_smaller_rules_have_a_test_each() {
    // Each cuota of a purchase is a line of its own.
    let id = |number, total| line_identities(&[cuota_line(1, number, total, "SOFÁ")]).remove(0);
    assert_ne!(id(1, 3), id(2, 3));
    assert_ne!(id(2, 3), id(2, 6));
    // Nobody sells in more than 72 cuotas: it is something else.
    let l = cuota_line(1, 3, 80, "SOFÁ");
    assert_eq!(only(l, vec![]).proposal, create());
    // A cuota that another line is recognised as says by which.
    let two = vec![cuota("a", 2, 6, "Sofá"), cuota("b", 2, 6, "Mesa")];
    let lines = vec![cuota_line(1, 2, 6, "SOFÁ"), cuota_line(2, 2, 6, "COMPRA")];
    let m = run_with(lines, vec![], two, vec![]);
    assert_eq!(m["card-1"].proposal, known("a 2/6"));
    let taken: Vec<_> = m["card-2"]
        .candidates
        .iter()
        .map(|c| c.taken.clone())
        .collect();
    assert_eq!(taken, [Some(TakenBy::Row("card-1".into())), None]);
    // Recorded and staged ones together are 20 at most.
    let saved = |n| entry(&format!("e{n:02}"), SAVINGS, 10, "Traspaso", 7_000);
    let lines = vec![
        traspaso(SAVINGS, 1, 10, 7_000),
        traspaso(CHECKING, 1, 10, -7_000),
    ];
    let m = run(lines, (0..20).map(saved).collect());
    assert_eq!(m["savings-1"].candidates.len(), 20);
}

/// Keys made from these are stored: a change would make every imported line look new.
#[test]
fn f56_what_identifies_a_line_never_changes() {
    let bus = |row| line(CHECKING, row, 10, " BUS  Ficticio", -800);
    let power = |row| Line {
        text: "Nota".into(),
        label: Some(SheetLabel {
            part: "expense".into(),
            name: "Luz".into(),
        }),
        ..bus(row)
    };
    assert_eq!(
        line_identities(&[bus(1), power(2), power(3), cuota_line(4, 2, 6, "SOFÁ")]),
        [
            "1|checking|2026-11-10|-800|CLP|0/0||bus ficticio",
            "1|checking|2026-11-10|-800|CLP|0/0|expense 3:luz|nota",
            "2|checking|2026-11-10|-800|CLP|0/0|expense 3:luz|nota",
            "1|card|2026-11-05|-5000|CLP|2/6||sofa",
        ]
    );
}

/// What became of one line of a real transfer. The number is how many days late it came.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Absent,
    /// Waiting for a proposal, in the first file or in another one.
    Open(u32, bool),
    /// The user omitted it, or said it is new.
    LeftOut(u32),
    /// The user joined it to its own recorded transfer.
    Joined(u32),
    /// The user paired it with the other line of its transfer.
    Paired(u32),
    /// An earlier import took it.
    Used(u32),
}

impl Side {
    fn late(self) -> Option<u32> {
        match self {
            Self::Absent => None,
            Self::Open(late, _)
            | Self::LeftOut(late)
            | Self::Joined(late)
            | Self::Paired(late)
            | Self::Used(late) => Some(late),
        }
    }

    fn is_settled(self) -> bool {
        matches!(self, Self::Joined(_) | Self::Used(_))
    }
}

/// A transfer that really happened, and how it was recorded.
#[derive(Clone, Copy, Debug)]
struct Real {
    date: u32,
    recorded_on: Option<u32>,
    from: Side,
    to: Side,
    account: &'static str,
    kind: FileKind,
}

impl Real {
    fn sides(&self) -> [(&'static str, i64, Side); 2] {
        [
            (CHECKING, -7_000, self.from),
            (self.account, 7_000, self.to),
        ]
    }

    /// Whether it can happen: only what is recorded can be used or joined, and the user pairs
    /// the lines of a transfer that is not, from one of them or from both.
    fn is_possible(&self) -> bool {
        let sides = [self.from, self.to];
        let paired = sides.iter().filter(|s| matches!(s, Side::Paired(_)));
        match (self.recorded_on, paired.count()) {
            (Some(_), n) => n == 0,
            (None, 1) => sides.iter().any(|s| matches!(s, Side::Open(..))),
            (None, _) => !sides.iter().any(|s| s.is_settled()),
        }
    }
}

/// Transfers of one amount in every combination of the given values.
fn reals(
    dates: &[u32],
    late_records: &[Option<i32>],
    sides: &[Side],
    account: &'static str,
    kind: FileKind,
) -> Vec<Real> {
    let mut all = vec![];
    for &date in dates {
        for &late in late_records {
            for &from in sides {
                for &to in sides {
                    all.push(Real {
                        date,
                        recorded_on: late.map(|n| date.checked_add_signed(n).unwrap()),
                        from,
                        to,
                        account,
                        kind,
                    });
                }
            }
        }
    }
    all.retain(Real::is_possible);
    all
}

/// Whether all that the app sees could be a single transfer: one recorded at most, two accounts
/// at most, one line of each, and those of one kind of file at most a day apart (DEC-504). What
/// is settled on both sides is no longer in question.
fn could_be_one(world: &[Real]) -> bool {
    let is_settled = |r: &&Real| r.from.is_settled() && r.to.is_settled();
    let open: Vec<&Real> = world.iter().filter(|r| !is_settled(r)).collect();
    let mut lines: BTreeMap<(&str, FileKind), usize> = BTreeMap::new();
    let mut dates: BTreeMap<FileKind, Vec<u32>> = BTreeMap::new();
    let mut accounts = BTreeSet::new();
    for real in &open {
        for (account, _, side) in real.sides() {
            if side != Side::Absent {
                *lines.entry((account, real.kind)).or_default() += 1;
            }
            if side != Side::Absent || real.recorded_on.is_some() {
                accounts.insert(account);
            }
            let late = side.late().into_iter();
            dates
                .entry(real.kind)
                .or_default()
                .extend(late.map(|late| real.date + late));
        }
    }
    let is_near = |days: &Vec<u32>| match (days.iter().min(), days.iter().max()) {
        (Some(first), Some(last)) => last - first <= 1,
        _ => true,
    };
    open.iter().filter(|r| r.recorded_on.is_some()).count() <= 1
        && accounts.len() <= 2
        && lines.values().all(|n| *n <= 1)
        && dates.values().all(is_near)
}

/// Whether a line could be transfer `e`'s for all that the app sees, though it is not: no other
/// recorded one can still take a line there, and the lines that could be `e`'s are one a side at
/// most, on its two accounts, a day apart at most in each kind of file (DEC-504).
fn could_be(world: &[Real], e: usize, account: &str, kind: FileKind, day: u32) -> bool {
    let fits_too = |(n, r): (usize, &Real)| {
        let mut sides = r.sides().into_iter();
        let open = |s: Side| r.kind != kind || !s.is_settled();
        n != e && r.recorded_on.is_some() && sides.any(|(a, _, s)| a == account && open(s))
    };
    if world.iter().enumerate().any(fits_too) {
        return false;
    }
    let is_taken = |account: &str, kind: FileKind| {
        let mut sides = world[e].sides().into_iter();
        world[e].kind == kind && sides.any(|(a, _, s)| a == account && s.is_settled())
    };
    let mut lines: BTreeMap<(&str, FileKind), usize> = BTreeMap::new();
    let mut dates: BTreeMap<FileKind, Vec<u32>> = BTreeMap::new();
    for (n, real) in world.iter().enumerate() {
        for (side_account, _, side) in real.sides() {
            // What another recorded one took is not this one's.
            if side == Side::Absent || (n != e && side.is_settled()) {
                continue;
            }
            let date = side.late().map(|late| real.date + late);
            if n != e && is_taken(side_account, real.kind) {
                // Nor is this line, but it may be the other side of the one in question.
                if side_account != account && date.is_some_and(|d| d.abs_diff(day) <= 1) {
                    return false;
                }
                continue;
            }
            if side_account != CHECKING && side_account != world[e].account {
                return false;
            }
            *lines.entry((side_account, real.kind)).or_default() += 1;
            dates.entry(real.kind).or_default().extend(date);
        }
    }
    lines.values().all(|n| *n <= 1)
        && dates.values().all(|days| {
            let ends = days.iter().min().zip(days.iter().max());
            ends.is_none_or(|(first, last)| last - first <= 1)
        })
}

#[derive(Default)]
struct Tally {
    joined: usize,
    wrong: Vec<String>,
    /// Joined to another transfer that nothing tells apart: whether everything the app sees could
    /// be one transfer, and whether the recorded one has a line of its own in review.
    untold: BTreeMap<(bool, bool), usize>,
}

/// Runs the matching over what the app would see of `world`, and counts what its lines were
/// joined to.
fn check_world(world: &[Real], tally: &mut Tally) {
    let (mut lines, mut recorded, mut truth) = (vec![], vec![], vec![]);
    for (n, real) in world.iter().enumerate() {
        let id = format!("t{n}");
        if let Some(date) = real.recorded_on {
            let mut t = transfer(&id, CHECKING, real.account, date, "Traspaso", 7_000);
            for (side, (_, _, state)) in t.sides.iter_mut().zip(real.sides()) {
                if let Side::Used(late) = state {
                    side.used_by = by(real.kind, real.date + late);
                }
            }
            recorded.push(t);
        }
        let row = i64::try_from(n).unwrap() + 1;
        for (account, amount, state) in real.sides() {
            let Some(late) = state.late().filter(|_| !matches!(state, Side::Used(_))) else {
                continue;
            };
            let mut l = traspaso(account, row, real.date + late, amount);
            if real.kind == FileKind::Workbook {
                l = in_workbook(l);
            }
            if state == Side::Open(late, true) {
                l.batch_id += " elsewhere";
            }
            let other = if account == CHECKING {
                real.account
            } else {
                CHECKING
            };
            l.held = match state {
                Side::LeftOut(_) => Some(Held::Nothing),
                Side::Joined(_) => Some(Held::Entry(id.clone())),
                Side::Paired(_) => Some(Held::Row(format!("{other}-{row}"))),
                _ => None,
            };
            if l.held.is_none() {
                truth.push((l.row_id.clone(), n, account, real.date + late));
            }
            lines.push(l);
        }
    }
    let is_single = world.len() == 1 && world[0].recorded_on.is_some();
    let m = run(lines, recorded);
    for (row, own, account, day) in truth {
        let (real, kind) = (&world[own], world[own].kind);
        let is_paired = |s: Side| matches!(s, Side::Paired(_));
        let has_pair = is_paired(real.from) || is_paired(real.to);
        match &m[&row].proposal {
            Some(Proposal::Merge { entry_id }) if *entry_id == format!("t{own}") => {
                tally.joined += 1;
            }
            // The user said, on the other side, which transfer it is.
            Some(Proposal::Transfer { row_id, .. })
                if has_pair && row_id.split('-').nth(1) == row.split('-').nth(1) => {}
            proposal if has_pair => {
                tally
                    .wrong
                    .push(format!("{row} is {proposal:?}, not its pair, in {world:?}"));
            }
            Some(Proposal::Merge { entry_id }) => {
                let e: usize = entry_id[1..].parse().unwrap();
                if !could_be(world, e, account, kind, day) {
                    tally
                        .wrong
                        .push(format!("{row} joins {entry_id} in {world:?}"));
                    continue;
                }
                let in_review = |s: Side| s != Side::Absent && !s.is_settled();
                let has_a_line = in_review(world[e].from) || in_review(world[e].to);
                *tally
                    .untold
                    .entry((could_be_one(world), has_a_line))
                    .or_default() += 1;
            }
            // What is recorded is never new, nor a transfer to record.
            Some(Proposal::Create { .. } | Proposal::Transfer { .. })
                if real.recorded_on.is_some() =>
            {
                tally
                    .wrong
                    .push(format!("{row} is recorded again in {world:?}"));
            }
            _ => assert!(!is_single, "{row}, a single one's, waits in {world:?}"),
        }
    }
}

/// Transfers that can come first, and those that can come beside each of them.
type Family = (Vec<Real>, Vec<Vec<Real>>);

fn check_families(families: &[Family], check: &mut impl FnMut(&[Real])) {
    for (first, seconds) in families {
        for a in first {
            check(&[*a]);
            for b in seconds.iter().flatten() {
                check(&[*a, *b]);
            }
        }
    }
}

/// F86: the same, when earlier imports have lines that came a day late.
#[test]
fn f86_no_line_joins_another_transfer_told_apart_by_a_committed_line() {
    use FileKind::{Statement, Workbook};
    let sides = [
        Side::Absent,
        Side::Open(0, false),
        Side::Open(1, true),
        Side::Used(0),
        Side::Used(1),
    ];
    let days = [8, 9, 10, 11, 12, 13];
    let near = [None, Some(-1), Some(0), Some(1)];
    let of = |dates: &[u32], account, kind| reals(dates, &near, &sides, account, kind);
    let families = [Statement, Workbook].map(|kind| {
        let seconds = vec![
            of(&days, SAVINGS, Statement),
            of(&days, CARD, Statement),
            of(&days, SAVINGS, Workbook),
        ];
        (of(&[10], SAVINGS, kind), seconds)
    });
    let (mut seen, mut tally) = (0, Tally::default());
    check_families(&families, &mut |world| {
        seen += 1;
        check_world(world, &mut tally);
    });
    let wrong = &tally.wrong;
    let some: Vec<_> = wrong.iter().step_by(wrong.len() / 8 + 1).collect();
    assert!(wrong.is_empty(), "{} of {seen}: {some:#?}", wrong.len());
    assert!(tally.joined > 10_000, "{}", tally.joined);
    // Excused and counted, as below: all that the app sees could be one transfer (DEC-535).
    let untold = [((true, false), 7_040), ((true, true), 11_060)];
    assert_eq!(tally.untold, untold.into());
}

/// DEC-530 and DEC-532 over every small case: one, two or three transfers of one amount, with
/// what the user decided meanwhile. Excused is only a line that nothing the app sees tells from
/// the recorded one's.
#[test]
fn no_line_joins_another_transfer_that_can_be_told_apart() {
    use FileKind::{Statement, Workbook};
    let here = [
        Side::Absent,
        Side::Open(0, false),
        Side::Open(1, false),
        Side::Used(0),
    ];
    let files = [
        Side::Absent,
        Side::Open(0, false),
        Side::Open(0, true),
        Side::Open(1, true),
        Side::Used(0),
    ];
    let decided = [
        Side::Absent,
        Side::Open(0, false),
        Side::Open(1, false),
        Side::LeftOut(0),
        Side::Joined(0),
        Side::Paired(0),
    ];
    let few = [
        Side::Absent,
        Side::Open(0, false),
        Side::LeftOut(0),
        Side::Used(0),
    ];
    let near = [None, Some(-1), Some(0), Some(1)];
    let exact = [None, Some(0)];
    let of = |dates: &[u32], records: &[Option<i32>], sides: &[Side], account, kind| {
        reals(dates, records, sides, account, kind)
    };
    let days = [10, 11, 12, 13];
    let families = [
        (
            of(&[10], &near, &here, SAVINGS, Statement),
            vec![
                of(&days, &near, &here, SAVINGS, Statement),
                of(&days, &near, &here, CARD, Statement),
                of(&days, &exact, &here, SAVINGS, Workbook),
            ],
        ),
        (
            of(&[10], &exact, &files, SAVINGS, Statement),
            vec![
                of(&days, &exact, &files, SAVINGS, Statement),
                of(&days, &exact, &files, CARD, Statement),
                of(&days, &exact, &files, SAVINGS, Workbook),
            ],
        ),
        (
            of(&[10], &exact, &decided, SAVINGS, Statement),
            vec![
                of(&days, &exact, &decided, SAVINGS, Statement),
                of(&days, &exact, &decided, CARD, Statement),
                of(&days, &exact, &decided, SAVINGS, Workbook),
            ],
        ),
    ];
    let (mut seen, mut tally) = (0, Tally::default());
    let mut check = |world: &[Real]| {
        seen += 1;
        check_world(world, &mut tally);
    };
    check_families(&families, &mut check);
    let others = of(&[10, 11, 12], &exact, &few, SAVINGS, Statement);
    for a in of(&[10], &exact, &few, SAVINGS, Statement) {
        for (n, b) in others.iter().enumerate() {
            for c in &others[n..] {
                check(&[a, *b, *c]);
            }
        }
    }
    let wrong = &tally.wrong;
    let some: Vec<_> = wrong.iter().step_by(wrong.len() / 8 + 1).collect();
    assert!(wrong.is_empty(), "{} of {seen}: {some:#?}", wrong.len());
    assert!(
        tally.joined > 10_000,
        "{}: the rule asks about everything",
        tally.joined
    );
    // Excused, and counted so that a change in any of them is seen. The second of each pair is
    // whether the recorded transfer has a line of its own in review.
    let all_could_be_one = [((true, false), 2_363), ((true, true), 6_660)];
    // The rest is another recorded transfer that already has its line on that account.
    let beside_a_settled_one = [((false, false), 116), ((false, true), 32)];
    let untold = all_could_be_one.into_iter().chain(beside_a_settled_one);
    assert_eq!(tally.untold, untold.collect());
}

/// F86: a committed line says which day it was, as one in review does.
#[test]
fn f86_a_line_too_far_from_the_committed_side_is_not_joined() {
    let t = |used_by: Vec<EarlierUse>| {
        let mut t = transfer("t", CHECKING, SAVINGS, 11, "Traspaso", 7_000);
        t.sides[0].used_by = used_by;
        vec![t]
    };
    let into = |date| traspaso(SAVINGS, 2, date, 7_000);
    let (bank, book) = (FileKind::Statement, FileKind::Workbook);
    for (committed, date) in [(10, 12), (12, 10), (13, 11), (9, 11)] {
        let m = only(into(date), t(by(bank, committed)));
        assert_eq!(m.proposal, choose(), "{committed} {date}");
        // It stays there to be picked.
        let target = MatchTarget::RecordedTransfer {
            entry_id: "t".into(),
        };
        assert_eq!(targets(&m), [target]);
        assert_eq!(m.candidates[0].taken, None);
        // Each kind of file has its own dates.
        assert_eq!(
            only(into(date), t(by(book, committed))).proposal,
            merge("t")
        );
        let both = [by(book, committed), by(bank, date)].concat();
        assert_eq!(only(into(date), t(both)).proposal, merge("t"));
        let both = [by(book, date), by(bank, committed)].concat();
        assert_eq!(only(into(date), t(both)).proposal, choose());
    }
    for (committed, date) in [(10, 11), (11, 10), (11, 11), (11, 12), (12, 13)] {
        let m = only(into(date), t(by(bank, committed)));
        assert_eq!(m.proposal, merge("t"), "{committed} {date}");
    }
    // One whose day isn't known can't show that it is near.
    let unknown = |kind| vec![EarlierUse { kind, date: None }];
    assert_eq!(only(into(11), t(unknown(bank))).proposal, choose());
    assert_eq!(only(into(11), t(unknown(book))).proposal, merge("t"));
}

/// A purchase of 90.000 on the card, recorded by hand on November 5.
fn by_hand(id: &str, amount: i64) -> RecordedEntry {
    entry(id, CARD, 5, "Zapatillas", -amount)
}

/// Its first cuota of 3.
fn first_cuota(row: i64, date: u32) -> Line {
    Line {
        installment: Some((1, 3)),
        ..line(CARD, row, date, "TIENDA FICTICIA", -30_000)
    }
}

fn whole(id: &str) -> MatchTarget {
    MatchTarget::WholePurchase {
        entry_id: id.into(),
    }
}

/// X-532, DEC-529: it would count twice, so the user decides.
#[test]
fn x532_the_first_cuota_of_a_purchase_recorded_by_hand_is_left_to_the_user() {
    for date in [3, 4, 5, 6, 7] {
        let m = only(first_cuota(1, date), vec![by_hand("e", 90_000)]);
        assert_eq!(targets(&m), [whole("e")], "{date}");
        assert_eq!(m.candidates[0].score, None);
        assert_eq!(m.proposal, choose());
    }
    // A peso per cuota, for the rounding.
    for amount in [89_997, 90_003] {
        let m = only(first_cuota(1, 5), vec![by_hand("e", amount)]);
        assert_eq!(targets(&m), [whole("e")], "{amount}");
        assert_eq!(m.proposal, choose());
    }
    // What a friend owes of it isn't in a category.
    let mut shared = by_hand("e", 90_000);
    shared.is_shared = true;
    shared.categories.clear();
    assert_eq!(
        targets(&only(first_cuota(1, 5), vec![shared])),
        [whole("e")]
    );
    // An import of the other kind of file doesn't say that this one is about something else.
    let mut used = by_hand("e", 90_000);
    used.sides[0].used_by = by(FileKind::Workbook, 5);
    assert_eq!(targets(&only(first_cuota(1, 5), vec![used])), [whole("e")]);
}

#[test]
fn x532_any_other_expense_leaves_the_first_cuota_as_a_new_purchase() {
    let purchase = Some(Proposal::InstallmentPurchase);
    let mut elsewhere = by_hand("e", 90_000);
    elsewhere.sides[0].account_id = CHECKING.into();
    let mut in_dollars = by_hand("e", 90_000);
    in_dollars.sides[0].amount = Money::new(-90_000, Currency::USD.code);
    let mut in_cuotas = by_hand("e", 90_000);
    in_cuotas.entry_type = EntryType::InstallmentPurchase;
    let mut used = by_hand("e", 90_000);
    used.sides[0].used_by = by(FileKind::Statement, 5);
    let others = [
        elsewhere,
        in_dollars,
        in_cuotas,
        used,
        by_hand("e", 89_996),
        by_hand("e", 90_004),
        by_hand("e", -90_000),
        transfer("e", CARD, CHECKING, 5, "Avance", 90_000),
    ];
    for (n, other) in others.into_iter().enumerate() {
        let m = only(first_cuota(1, 5), vec![other]);
        assert_eq!((targets(&m), m.proposal), (vec![], purchase.clone()), "{n}");
    }
    for date in [2, 8] {
        let m = only(first_cuota(1, date), vec![by_hand("e", 90_000)]);
        assert_eq!((targets(&m), m.proposal), (vec![], purchase.clone()));
    }
    let as_is = |installment, amount, is_bank: bool| {
        let l = Line {
            installment,
            amount: clp(amount),
            account_id: if is_bank { CHECKING } else { CARD }.into(),
            ..first_cuota(1, 5)
        };
        targets(&only(l, vec![by_hand("e", 90_000)]))
    };
    assert_eq!(as_is(Some((1, 1)), -30_000, false), []);
    assert_eq!(as_is(None, -30_000, false), []);
    assert_eq!(as_is(Some((1, 3)), 30_000, false), []);
    assert_eq!(as_is(Some((1, 3)), -30_000, true), []);
    // An amount that can't be multiplied fits nothing.
    assert_eq!(as_is(Some((1, 3)), i64::MIN + 1, false), []);
}

#[test]
fn x532_the_expense_is_shown_beside_whatever_else_the_line_may_be() {
    // A purchase recorded in cuotas is recognised first.
    let in_cuotas = RecordedCuota {
        amount: clp(30_000),
        ..cuota("p", 1, 3, "Tienda ficticia")
    };
    let m = run_with(
        vec![first_cuota(1, 5)],
        vec![by_hand("e", 90_000)],
        vec![in_cuotas],
        vec![],
    );
    assert_eq!(m["card-1"].proposal, known("p 1/3"));
    // Two that fit are both shown.
    let two = vec![by_hand("a", 90_000), by_hand("b", 90_001)];
    let m = only(first_cuota(1, 5), two);
    assert_eq!(targets(&m), [whole("a"), whole("b")]);
    assert_eq!(m.proposal, choose());
    // What the line would have been joined to is still there to be picked (N-539).
    let same = entry("same", CARD, 5, "Tienda ficticia", -30_000);
    let m = only(first_cuota(1, 5), vec![same.clone()]);
    assert_eq!(m.proposal, merge("same"));
    let m = only(first_cuota(1, 5), vec![same, by_hand("e", 90_000)]);
    assert_eq!(targets(&m), [whole("e"), duplicate("same")]);
    assert_eq!(m.candidates[1].score, Some(100));
    assert!(m.candidates.iter().all(|c| c.taken.is_none()));
    assert_eq!(m.proposal, choose());
    // Another line is proposed to join it.
    let whole_line = line(CARD, 1, 5, "ZAPATILLAS", -90_000);
    let m = run(
        vec![whole_line, first_cuota(2, 5)],
        vec![by_hand("e", 90_000)],
    );
    assert_eq!(m["card-1"].proposal, merge("e"));
    let holder = Some(TakenBy::Row("card-1".into()));
    assert_eq!(m["card-2"].candidates[0].taken, holder);
    assert_eq!(m["card-2"].proposal, choose());
    // However many others an earlier import used.
    let many = (0..30).map(|n| {
        let mut e = by_hand(&format!("e{n:02}"), 90_000);
        if n < 29 {
            e.sides[0].used_by = by(FileKind::Statement, 5);
        }
        e
    });
    let m = only(first_cuota(1, 5), many.collect());
    assert_eq!(targets(&m), [whole("e29")]);
    // Past the 20 that a row keeps it still waits, whatever else it fits.
    let free = |n| (0..n).map(|n| by_hand(&format!("e{n:02}"), 90_000));
    for n in [19, 20, 21, 30] {
        let same = entry("same", CARD, 5, "Tienda ficticia", -30_000);
        let m = only(first_cuota(1, 5), free(n).chain([same]).collect());
        assert_eq!((m.proposal, m.candidates.len()), (choose(), 20));
    }
    // The user already said that another line is it.
    let held = Line {
        held: Some(Held::Entry("e".into())),
        ..first_cuota(1, 5)
    };
    let m = run(vec![held, first_cuota(2, 5)], vec![by_hand("e", 90_000)]);
    let holder = Some(TakenBy::Row("card-1".into()));
    assert_eq!(m["card-2"].candidates[0].taken, holder);
    assert_eq!(m["card-2"].proposal, choose());
}

/// F88: a savings row waits where an ordinary one would, and still lists only what is recorded.
#[test]
fn f88_a_savings_row_waits_beside_an_opposite_row_of_another_transfer() {
    let t = || vec![transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000)];
    let ordinary = || in_workbook(traspaso(CHECKING, 1, 12, -7_000));
    let saved = || Line {
        is_savings: true,
        ..ordinary()
    };
    let into = |date| traspaso(SAVINGS, 2, date, 7_000);
    for row in [ordinary(), saved()] {
        let m = run(vec![row, into(13)], t());
        assert_eq!(m["checking-1"].proposal, choose());
    }
    let m = run(vec![saved(), into(13)], t());
    let target = MatchTarget::RecordedTransfer {
        entry_id: "t".into(),
    };
    assert_eq!(targets(&m["checking-1"]), [target]);
    // One that can join the same transfer is its other side.
    let m = run(vec![saved(), into(12)], t());
    assert_eq!(m["checking-1"].proposal, merge("t"));
    // What was recorded as an expense is joined as before (N-525).
    let spent = entry("e", CHECKING, 12, "Traspaso", -7_000);
    let m = run(vec![saved(), into(12)], vec![spent]);
    assert_eq!(m["checking-1"].proposal, merge("e"));
}

/// F89: it is already recorded, whatever the user did with it now.
#[test]
fn f89_an_imported_line_omitted_again_makes_no_other_line_wait() {
    let seen = |held| Line {
        seen: Some(Seen::Imported),
        held: Some(held),
        ..traspaso(CHECKING, 1, 10, -7_000)
    };
    let u = || vec![transfer("u", CHECKING, SAVINGS, 11, "Traspaso", 7_000)];
    let own = || traspaso(CHECKING, 2, 11, -7_000);
    let m = run(vec![seen(Held::Omitted), own()], u());
    assert_eq!(m["checking-2"].proposal, merge("u"));
    assert_eq!(m["checking-1"].proposal, None);
    // Nor is it the other side of another one.
    let m = run(
        vec![seen(Held::Omitted), traspaso(SAVINGS, 2, 11, 7_000)],
        u(),
    );
    assert_eq!(m["savings-2"].proposal, merge("u"));
    // Brought back as a new one, it may be any.
    let m = run(vec![seen(Held::Nothing), own()], u());
    assert_eq!(m["checking-2"].proposal, choose());
    // One never imported counts, omitted or not (DEC-532).
    let omitted = Line {
        seen: None,
        ..seen(Held::Omitted)
    };
    let m = run(vec![omitted, own()], u());
    assert_eq!(m["checking-2"].proposal, choose());
}

/// F90: a row that is already something else is not this one's other side.
#[test]
fn f90_an_opposite_row_the_user_joined_elsewhere_makes_no_line_wait() {
    let recorded = || {
        vec![
            transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000),
            transfer("v", DOLLARS, CARD, 10, "Pago", 7_000),
        ]
    };
    let into_card = |held| Line {
        held,
        ..line(CARD, 1, 10, "PAGO", 7_000)
    };
    let own = |held| {
        let lines = vec![traspaso(CHECKING, 1, 10, -7_000), into_card(held)];
        run(lines, recorded())["checking-1"].clone()
    };
    let m = own(Some(Held::Entry("v".into())));
    assert_eq!(m.proposal, merge("t"));
    // It is still listed as taken.
    assert_eq!(targets(&m).len(), 2);
    assert_eq!(m.candidates[1].taken, Some(TakenBy::Row("card-1".into())));
    for held in [None, Some(Held::Nothing), Some(Held::Omitted)] {
        assert_eq!(own(held).proposal, choose());
    }
}

/// The user converted the line's own other match: that is one more transfer of this amount.
#[test]
fn f90_a_row_that_converts_a_match_of_the_line_leaves_it_to_the_user() {
    let converts = Line {
        held: Some(Held::Entry("spent".into())),
        ..traspaso(SAVINGS, 1, 11, 7_000)
    };
    let lines = || vec![converts.clone(), traspaso(CHECKING, 1, 10, -7_000)];
    let spent = |account: &str| entry("spent", account, 11, "Traspaso", -7_000);
    // Whether or not the converting row could be the other side of the transfer.
    for to in [CARD, SAVINGS] {
        let t = || transfer("t", CHECKING, to, 10, "Traspaso", 7_000);
        let proposal = |e| run(lines(), vec![t(), e])["checking-1"].proposal.clone();
        assert_eq!(proposal(spent(CHECKING)), choose(), "{to}");
        // One of another account says nothing about this line, nor does one that it can't be.
        assert_eq!(proposal(spent(DOLLARS)), merge("t"), "{to}");
        for (kind, expected) in [
            (FileKind::Statement, merge("t")),
            (FileKind::Workbook, choose()),
        ] {
            let mut used = spent(CHECKING);
            used.sides[0].used_by = by(kind, 11);
            assert_eq!(proposal(used), expected, "{to}");
        }
        let taker = Line {
            held: Some(Held::Entry("spent".into())),
            ..traspaso(CHECKING, 2, 11, -7_000)
        };
        let all = lines().into_iter().chain([taker]).collect();
        let m = run(all, vec![t(), spent(CHECKING)]);
        assert_eq!(m["checking-1"].proposal, merge("t"), "{to}");
    }
    // Joining a recorded transfer converts nothing, and a late one puts nothing in question.
    let mut late = transfer("spent", CHECKING, SAVINGS, 6, "Traspaso", 7_000);
    late.paid = Some(paid(6, 5));
    let m = run(
        lines(),
        vec![transfer("t", CHECKING, CARD, 10, "Traspaso", 7_000), late],
    );
    assert_eq!(targets(&m["checking-1"]).len(), 3);
    assert_eq!(m["checking-1"].proposal, merge("t"));
    // The converted one is the line's best match: they are its two sides.
    let m = run(lines(), vec![spent(CHECKING)]);
    assert_eq!(m["checking-1"].proposal, merge("spent"));
}

/// F110 (DEC-552): the expense is the line's best match, but once converted it is one more transfer
/// of this amount.
#[test]
fn f110_a_line_whose_best_match_is_being_converted_waits_beside_a_similar_transfer() {
    let converts = |date| Line {
        held: Some(Held::Entry("spent".into())),
        ..traspaso(SAVINGS, 1, date, 7_000)
    };
    let spent = || entry("spent", CHECKING, 11, "Traspaso", -7_000);
    let beside = |other: RecordedEntry, converting: Line| {
        let lines = vec![converting, traspaso(CHECKING, 1, 11, -7_000)];
        run(lines, vec![spent(), other])["checking-1"]
            .proposal
            .clone()
    };
    let similar = |date| transfer("t", CHECKING, CARD, date, "Traspaso", 7_000);
    assert_eq!(beside(similar(10), converts(11)), choose());
    // Also when the converting row is too far from the line to be its other side.
    let mut early = spent();
    early.date = day(10);
    let lines = vec![converts(9), traspaso(CHECKING, 1, 11, -7_000)];
    let m = run(lines, vec![early, similar(13)]);
    assert_eq!(m["checking-1"].proposal, choose());
    // Nobody converts it: it is the best match.
    let untouched = Line {
        held: Some(Held::Nothing),
        ..line(SAVINGS, 1, 11, "ABONO", 9_000)
    };
    assert_eq!(beside(similar(10), untouched), merge("spent"));
    // Another amount or account, one that an earlier file used, or a late one, isn't similar.
    let elsewhere = transfer("t", DOLLARS, CARD, 10, "Traspaso", 7_000);
    let larger = transfer("t", CHECKING, CARD, 10, "Traspaso", 8_000);
    let mut used = similar(10);
    used.sides[0].used_by = by(FileKind::Statement, 10);
    let mut late = similar(6);
    late.paid = Some(paid(6, 5));
    for other in [elsewhere, larger, used, late] {
        assert_eq!(beside(other, converts(11)), merge("spent"));
    }
}

/// F111 (DEC-552): a savings row waits as any other does.
#[test]
fn f111_a_savings_row_waits_between_two_expenses_when_one_is_being_converted() {
    let ordinary = || in_workbook(traspaso(CHECKING, 1, 10, -7_000));
    let saved = || Line {
        is_savings: true,
        ..ordinary()
    };
    let expenses = || {
        let of = |id, date| entry(id, CHECKING, date, "Traspaso", -7_000);
        vec![of("first", 10), of("second", 11)]
    };
    let converts = |id: &str| Line {
        held: Some(Held::Entry(id.into())),
        ..traspaso(SAVINGS, 1, 11, 7_000)
    };
    for row in [ordinary(), saved()] {
        let m = run(vec![row, converts("second")], expenses());
        assert_eq!(m["checking-1"].proposal, choose());
    }
    let m = run(vec![saved(), converts("first")], expenses());
    assert_eq!(m["checking-1"].proposal, choose());
    // With no conversion, or with that expense alone, it is joined as before.
    let m = run(vec![saved()], expenses());
    assert_eq!(m["checking-1"].proposal, merge("first"));
    let alone = expenses().into_iter().take(1).collect();
    let m = run(vec![saved(), converts("first")], alone);
    assert_eq!(m["checking-1"].proposal, merge("first"));
}

/// F91: rules that no test missed when they were taken out.
#[test]
fn f91_a_row_accepted_as_a_payment_puts_no_transfer_in_question() {
    let t = || vec![transfer("t", CHECKING, SAVINGS, 11, "Traspaso", 7_000)];
    let own = || traspaso(CHECKING, 2, 11, -7_000);
    let accepted = |held| Line {
        held: Some(held),
        ..traspaso(CHECKING, 1, 10, -7_000)
    };
    for held in [
        Held::Recurring("rent".into()),
        Held::Installment("p 1/3".into()),
    ] {
        let m = run(vec![accepted(held), own()], t());
        assert_eq!(m["checking-2"].proposal, merge("t"));
    }
    let m = run(vec![accepted(Held::Nothing), own()], t());
    assert_eq!(m["checking-2"].proposal, choose());
}

#[test]
fn f91_a_known_cuota_puts_no_transfer_in_question() {
    // Money taken out of the card, beside a cuota of the same amount.
    let t = transfer("t", CARD, CHECKING, 5, "Avance", 5_000);
    let lines = vec![
        line(CARD, 1, 5, "AVANCE", -5_000),
        cuota_line(2, 2, 3, "TIENDA"),
    ];
    let m = run_with(lines, vec![t], vec![cuota("p", 2, 3, "Tienda")], vec![]);
    assert_eq!(m["card-1"].proposal, merge("t"));
    assert_eq!(m["card-2"].proposal, known("p 2/3"));
}

#[test]
fn f91_a_purchase_is_joined_beside_two_transfers_it_also_fits() {
    let recorded = vec![
        entry("lunch", CHECKING, 9, "Almuerzo", -7_000),
        transfer("t", CHECKING, SAVINGS, 10, "Traspaso", 7_000),
        transfer("u", CHECKING, SAVINGS, 11, "Traspaso", 7_000),
    ];
    let m = only(line(CHECKING, 1, 9, "ALMUERZO", -7_000), recorded);
    assert_eq!(m.candidates.len(), 3);
    assert_eq!(m.proposal, merge("lunch"));
}

#[test]
fn f91_a_transfer_told_by_a_bank_and_a_workbook_is_joined_by_all_its_rows() {
    let t = vec![transfer("t", CHECKING, SAVINGS, 11, "Traspaso", 7_000)];
    let out = |row, date| traspaso(CHECKING, row, date, -7_000);
    let into = |row, date| traspaso(SAVINGS, row, date, 7_000);
    let lines = vec![
        out(1, 10),
        into(1, 11),
        in_workbook(out(2, 12)),
        in_workbook(into(2, 12)),
    ];
    for m in run(lines, t).values() {
        assert_eq!(m.proposal, merge("t"), "{}", m.row_id);
    }
}

#[test]
fn x544_a_later_cuota_names_the_expense_that_an_earlier_file_brought() {
    let mut e = by_hand("e", 90_000);
    e.sides[0].used_by = by(FileKind::Statement, 5);
    let line = |number| Line {
        installment: Some((number, 3)),
        ..first_cuota(1, 5)
    };
    let m = only(line(2), vec![e.clone()]);
    assert_eq!((targets(&m), m.proposal), (vec![whole("e")], choose()));
    // The first one is what the file now says of that purchase (DEC-529).
    assert_eq!(targets(&only(line(1), vec![e])), []);
}

/// DEC-550: a later cuota names the expense too, as far back as months it has.
#[test]
fn x544_a_later_cuota_of_a_purchase_recorded_by_hand_is_left_to_the_user() {
    let cuota = |number| Line {
        installment: Some((number, 3)),
        ..first_cuota(1, 5)
    };
    let bought = |year, month, day| {
        let mut e = by_hand("e", 90_000);
        e.date = Date::new(year, month, day).unwrap();
        vec![e]
    };
    // The file may give the day of the purchase or the cuota's own.
    for (number, (year, month, day)) in [
        (2, (2026, 11, 7)),
        (2, (2026, 11, 5)),
        (2, (2026, 10, 5)),
        (2, (2026, 9, 5)),
        (3, (2026, 8, 5)),
    ] {
        let m = only(cuota(number), bought(year, month, day));
        assert_eq!(targets(&m), [whole("e")], "{number}: {year}-{month}-{day}");
        assert_eq!(m.proposal, choose());
    }
    let waits = Some(Proposal::Pending(Pending::ChooseInstallment));
    for (number, (year, month, day)) in [
        (2, (2026, 11, 8)),
        (2, (2026, 9, 4)),
        (3, (2026, 8, 4)),
        (2, (2025, 11, 5)),
    ] {
        let m = only(cuota(number), bought(year, month, day));
        assert_eq!((targets(&m), m.proposal), (vec![], waits.clone()), "{day}");
    }
    // Back into a shorter month of another year.
    let in_january = |e| {
        let l = Line {
            date: Date::new(2027, 1, 31).unwrap(),
            ..cuota(2)
        };
        targets(&only(l, e))
    };
    assert_eq!(in_january(bought(2026, 11, 30)), [whole("e")]);
    assert_eq!(in_january(bought(2026, 11, 29)), []);
    // All the cuotas, not the ones that are left.
    let left = only(cuota(2), vec![by_hand("e", 60_000)]);
    assert_eq!((targets(&left), left.proposal), (vec![], waits));
    // The nearest ones, when there are more than a row keeps.
    let many = (0..30).map(|n| {
        let mut e = by_hand(&format!("e{n:02}"), 90_000 - n % 3);
        e.date = day(5).add_days(n - 29).unwrap();
        e
    });
    let m = only(cuota(2), many.collect());
    let nearest: Vec<_> = (10..30).rev().map(|n| whole(&format!("e{n}"))).collect();
    assert_eq!(targets(&m), nearest);
}
