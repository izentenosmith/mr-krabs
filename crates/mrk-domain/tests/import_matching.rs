//! Matching rules of an import under review (REQ-506, REQ-507, REQ-508), through the domain's
//! public functions. The same rules over a database are in `mr-krabs-core`'s `import_matching`.

use std::collections::BTreeMap;
use std::time::Instant;

use mrk_domain::CategoryKind;
use mrk_domain::card::CardDays;
use mrk_domain::import_match::{
    AccountFacts, EarlierLine, EntryType, Held, Line, LineMatch, MatchInput, MatchTarget,
    NotConvertible, PaidItem, Pending, Proposal, RecordedCategory, RecordedCuota, RecordedEntry,
    RecordedSide, Seen, TakenBy, UnpaidItem, line_identities, match_lines, seen_before,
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
        installment: None,
        has_category: false,
        is_savings: false,
        seen: None,
        held: None,
    }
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
        is_used: false,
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
    used[0].sides[0].is_used = true;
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
    assert_eq!(m["card-1"].proposal, merge("t"));
    // Its account side came from an earlier statement: the card's is still free.
    let mut half = paid();
    half.sides[0].is_used = true;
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
    // A shared word or the same due month, not neither.
    let same_word = cuota_line(1, 5, 12, "REFRIGERADOR 123");
    let other_word = cuota_line(1, 5, 12, "COMERCIO 123");
    assert_eq!(
        proposal(same_word.clone(), fridge("2026-12")),
        known("fridge 2/9")
    );
    assert_eq!(
        proposal(other_word.clone(), fridge("2026-11")),
        known("fridge 2/9")
    );
    assert_eq!(proposal(other_word.clone(), fridge("2026-12")), asks);
    // After the card closes, the line is due in December.
    let late = Line {
        date: day(11),
        ..other_word
    };
    assert_eq!(proposal(late.clone(), fridge("2026-11")), asks);
    assert_eq!(proposal(late, fridge("2026-12")), known("fridge 2/9"));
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
    prop::collection::vec((account, 8u32..14, text, amount, 0u8..10), size)
}

fn lines_of(seeds: &[Seed]) -> Vec<Line> {
    let build = |(row, &(account, date, text, amount, extra)): (i64, &Seed)| {
        let mut l = line(account, row, date, text, amount);
        match extra {
            0 => l.held = Some(Held::Nothing),
            1 => l.held = Some(Held::Entry("e1".into())),
            2 => l.seen = Some(Seen::Imported),
            3 | 4 => l.installment = Some((2, 3)),
            5 => l.held = Some(Held::Installment("p0 2/3".into())),
            6 => l.held = Some(Held::Recurring("r0".into())),
            _ => {}
        }
        l
    };
    (1..).zip(seeds).map(build).collect()
}

fn entries_of(seeds: &[Seed]) -> Vec<RecordedEntry> {
    let build = |(i, &(account, date, text, amount, extra)): (i32, &Seed)| {
        let id = format!("e{i}");
        let e = if extra < 3 && account != SAVINGS {
            transfer(&id, account, SAVINGS, date, text, amount.abs())
        } else {
            entry(&id, account, date, text, amount)
        };
        RecordedEntry {
            paid: (extra % 2 == 0).then(|| paid(date, 4)),
            ..e
        }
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
        prop_assert_eq!(&run_with(lines.clone(), entries, cuotas, items), &expected);

        // One row per transaction side, cuota and item, and both sides of a transfer agree.
        let by_id: BTreeMap<_, _> = lines.iter().map(|l| (l.row_id.clone(), l)).collect();
        let mut merged = std::collections::BTreeSet::new();
        for m in expected.values() {
            let l = by_id[&m.row_id];
            match &m.proposal {
                Some(Proposal::Merge { entry_id }) => {
                    prop_assert!(merged.insert((entry_id.clone(), l.account_id.clone())));
                    // The first one, and by more than any other (DEC-524).
                    let first = &m.candidates[0];
                    let is_it = match &first.target {
                        MatchTarget::Duplicate { entry_id: id }
                        | MatchTarget::RecordedTransfer { entry_id: id } => id == entry_id,
                        _ => false,
                    };
                    prop_assert!(is_it && first.taken.is_none() && first.score >= Some(80));
                    let mut others = m.candidates[1..].iter();
                    prop_assert!(others.all(|c| c.score.is_some() && c.score < first.score));
                }
                Some(Proposal::Transfer { account_id, row_id }) => {
                    prop_assert_eq!(&by_id[row_id].account_id, account_id);
                    let back = Proposal::Transfer {
                        account_id: l.account_id.clone(),
                        row_id: m.row_id.clone(),
                    };
                    prop_assert_eq!(expected[row_id].proposal.clone(), Some(back));
                }
                Some(
                    Proposal::InstallmentKnown { installment_id: id }
                    | Proposal::Create { recurring_rule_id: Some(id) },
                ) => {
                    prop_assert!(merged.insert((id.clone(), String::new())));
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
    let build = |same: bool| {
        let lines = (0..N).map(|i| {
            let amount = if same { 5_000 } else { 5_000 + i };
            let sign = if i % 2 == 0 { -1 } else { 1 };
            line(CHECKING, i, 10, "BUS FICTICIO", sign * amount)
        });
        let entries = (0..N).map(|i| {
            let amount = if same { 5_000 } else { 5_000 + i };
            entry(&format!("e{i:05}"), CHECKING, 10, "Bus ficticio", -amount)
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
    let (ordinary, _) = time(&build(false));
    let (hostile, out) = time(&build(true));
    let most = out.iter().map(|m| m.candidates.len()).max();
    assert_eq!(most, Some(20));
    assert!(hostile < ordinary * 30, "{hostile:?} against {ordinary:?}");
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
    half.sides[0].is_used = true;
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
    used[1].sides[0].is_used = true;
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
