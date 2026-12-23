//! Acceptance tests for M3 slice S1 (share domain), written from `.workflow/brief.md`
//! through the public API of `mrk_domain` and `mrk_money` only. One test per criterion (AC1–AC25).

use mrk_domain::{
    CurrencyBalance, EntryKind, Net, Participant, Remaining, Scope, Settlement, Share, ShareError,
    SharedEntry, ShownMode, SplitInput, payer_of, remaining, settle_up, shown_mode, split,
    validate_settlement,
};
use mrk_money::{Currency, CurrencyCode, Money, MoneyError, parse_percent_es_cl};
use proptest::prelude::*;

const CLP: CurrencyCode = Currency::CLP.code;
const USD: CurrencyCode = Currency::USD.code;

fn clp(v: i64) -> Money {
    Money::new(v, CLP)
}

fn usd(v: i64) -> Money {
    Money::new(v, USD)
}

fn a() -> Participant {
    Participant::Member("a".to_owned())
}

fn b() -> Participant {
    Participant::Member("b".to_owned())
}

fn friend() -> Participant {
    Participant::External("f".to_owned())
}

fn members() -> Vec<String> {
    vec!["a".to_owned(), "b".to_owned()]
}

fn share(p: Participant, amount: Money) -> Share {
    Share {
        participant: p,
        amount,
    }
}

fn amounts(shares: &[Share]) -> Vec<(Participant, i64)> {
    shares
        .iter()
        .map(|s| (s.participant.clone(), s.amount.minor))
        .collect()
}

fn entry(id: &str, date: &str, payer: &str, shares: Vec<Share>) -> SharedEntry {
    SharedEntry {
        id: id.to_owned(),
        date: date.to_owned(),
        payer: payer.to_owned(),
        shares,
    }
}

fn settlement(id: &str, date: &str, from: &str, to: &str, amount: Money) -> Settlement {
    Settlement {
        id: id.to_owned(),
        date: date.to_owned(),
        from: from.to_owned(),
        to: to.to_owned(),
        amount,
    }
}

fn owes(debtor: &str, creditor: &str, amount: Money) -> Net {
    Net::Owes {
        debtor: debtor.to_owned(),
        creditor: creditor.to_owned(),
        amount,
    }
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

fn in_currency(balances: &[CurrencyBalance], currency: CurrencyCode) -> CurrencyBalance {
    balances
        .iter()
        .find(|c| c.currency == currency)
        .cloned()
        .unwrap_or_else(|| panic!("no balance in {currency}"))
}

/// A pays 10 000 CLP, shared equally with B: B owes A 5 000.
fn a_pays_10000_equal(id: &str, date: &str) -> SharedEntry {
    entry(
        id,
        date,
        "a",
        vec![share(a(), clp(5_000)), share(b(), clp(5_000))],
    )
}

fn personal(owner: &str) -> Scope {
    Scope::Personal {
        owner: owner.to_owned(),
    }
}

// --- Split ---------------------------------------------------------------------------------

#[test]
fn ac1_equal_split_between_two_members_gives_the_odd_unit_to_the_payer() {
    let s = split(
        clp(10_001),
        "a",
        &members(),
        &SplitInput::Equal(vec![a(), b()]),
    )
    .unwrap();
    assert_eq!(amounts(&s.shares), vec![(a(), 5_001), (b(), 5_000)]);
    assert_eq!(s.member_total, clp(10_001));
    assert_eq!(s.external_total, clp(0));
}

#[test]
fn ac2_payer_is_first_in_allocation_order_whatever_the_input_order() {
    let s = split(
        clp(10_001),
        "a",
        &members(),
        &SplitInput::Equal(vec![b(), a()]),
    )
    .unwrap();
    assert_eq!(amounts(&s.shares), vec![(b(), 5_000), (a(), 5_001)]);
}

#[test]
fn ac3_percent_text_parses_to_basis_points() {
    for (text, bp) in [
        ("33,33 %", 3333),
        ("33,33%", 3333),
        ("50", 5000),
        ("100 %", 10_000),
        ("0", 0),
    ] {
        assert_eq!(parse_percent_es_cl(text), Ok(bp), "{text:?}");
    }
    for text in ["", "-5", "33,333", "1.5", "abc", "%"] {
        assert_eq!(
            parse_percent_es_cl(text),
            Err(MoneyError::InvalidPercent(text.to_owned())),
            "{text:?}"
        );
    }
}

#[test]
fn ac4_percent_split_uses_basis_points_and_must_total_100() {
    let s = split(
        clp(10_000),
        "a",
        &members(),
        &SplitInput::Percent(vec![(a(), 3333), (b(), 6667)]),
    )
    .unwrap();
    assert_eq!(amounts(&s.shares), vec![(a(), 3_333), (b(), 6_667)]);

    for (pa, pb, sum) in [(3333, 6666, 9_999), (3334, 6667, 10_001)] {
        assert_eq!(
            split(
                clp(10_000),
                "a",
                &members(),
                &SplitInput::Percent(vec![(a(), pa), (b(), pb)])
            ),
            Err(ShareError::PercentNotHundred { sum_bp: sum })
        );
    }
}

#[test]
fn ac5_fixed_split_must_sum_to_the_total_and_names_the_signed_remainder() {
    let fixed = |pa, pb| SplitInput::Fixed(vec![(a(), clp(pa)), (b(), clp(pb))]);
    let s = split(clp(10_000), "a", &members(), &fixed(7_000, 3_000)).unwrap();
    assert_eq!(amounts(&s.shares), vec![(a(), 7_000), (b(), 3_000)]);
    assert_eq!(
        split(clp(10_000), "a", &members(), &fixed(7_000, 2_000)),
        Err(ShareError::FixedMismatch {
            remainder: clp(1_000)
        })
    );
    assert_eq!(
        split(clp(10_000), "a", &members(), &fixed(7_000, 4_000)),
        Err(ShareError::FixedMismatch {
            remainder: clp(-1_000)
        })
    );
}

#[test]
fn ac6_external_share_forms_the_receivable_part() {
    let s = split(
        clp(15_000),
        "a",
        &members(),
        &SplitInput::Equal(vec![a(), b(), friend()]),
    )
    .unwrap();
    assert_eq!(
        amounts(&s.shares),
        vec![(a(), 5_000), (b(), 5_000), (friend(), 5_000)]
    );
    assert_eq!(s.member_total, clp(10_000));
    assert_eq!(s.external_total, clp(5_000));
}

#[test]
fn ac7_recurring_occurrence_splits_by_basis_point_weights_payer_first() {
    let weights = |wa, wb| SplitInput::Percent(vec![(a(), wa), (b(), wb)]);
    let s = split(usd(10_001), "b", &members(), &weights(5000, 5000)).unwrap();
    assert_eq!(amounts(&s.shares), vec![(a(), 5_000), (b(), 5_001)]);
    assert_eq!(
        split(usd(10_001), "b", &members(), &weights(5000, 4000)),
        Err(ShareError::PercentNotHundred { sum_bp: 9_000 })
    );
}

#[test]
fn ac8_remaining_reports_what_a_partial_split_leaves() {
    assert_eq!(
        remaining(clp(10_000), &SplitInput::Fixed(vec![(a(), clp(7_000))])),
        Ok(Remaining::Fixed(clp(3_000)))
    );
    assert_eq!(
        remaining(clp(10_000), &SplitInput::Fixed(vec![(a(), clp(12_000))])),
        Ok(Remaining::Fixed(clp(-2_000)))
    );
    assert_eq!(
        remaining(clp(10_000), &SplitInput::Percent(vec![(a(), 2500)])),
        Ok(Remaining::Percent {
            bp: 7_500,
            amount: clp(7_500)
        })
    );
    assert_eq!(
        remaining(clp(10_000), &SplitInput::Equal(vec![a()])),
        Ok(Remaining::None)
    );
}

#[test]
fn ac9_shown_mode_is_equal_only_when_equal_parts_reproduce_the_shares() {
    let mode = |pa, pb| {
        shown_mode(
            clp(10_001),
            "a",
            &[share(a(), clp(pa)), share(b(), clp(pb))],
        )
    };
    assert_eq!(mode(5_001, 5_000), ShownMode::Equal);
    assert_eq!(mode(5_000, 5_001), ShownMode::Fixed);
    assert_eq!(
        shown_mode(
            clp(10_000),
            "a",
            &[share(a(), clp(7_000)), share(b(), clp(3_000))]
        ),
        ShownMode::Fixed
    );
}

// --- Settle-up ------------------------------------------------------------------------------

#[test]
fn ac10_fifty_fifty_paid_by_a_means_b_owes_a_half() {
    let r = settle_up(["a", "b"], &[a_pays_10000_equal("e1", "2026-12-01")], &[]).unwrap();
    let c = in_currency(&r, CLP);
    assert_eq!(c.net, owes("b", "a", clp(5_000)));
    assert_eq!(c.open_entries, ids(&["e1"]));
    assert!(c.open_settlements.is_empty());
}

#[test]
fn ac11_percent_fixed_and_partner_paid_entries_net_out() {
    let entries = [
        // B pays 4 000, A's fixed share 1 000: A owes B 1 000.
        entry(
            "e2",
            "2026-12-05",
            "b",
            vec![share(a(), clp(1_000)), share(b(), clp(3_000))],
        ),
        // A pays 10 000, B 30 %: B owes A 3 000.
        entry(
            "e3",
            "2026-12-02",
            "a",
            vec![share(a(), clp(7_000)), share(b(), clp(3_000))],
        ),
        // A pays for themself only, same date as e2: no effect, ordered by id before e2.
        entry("e1", "2026-12-05", "a", vec![share(a(), clp(1_000))]),
    ];
    let c = in_currency(&settle_up(["a", "b"], &entries, &[]).unwrap(), CLP);
    assert_eq!(c.net, owes("b", "a", clp(2_000)));
    assert_eq!(c.open_entries, ids(&["e3", "e1", "e2"]));
}

#[test]
fn ac12_a_full_settlement_zeroes_the_balance_and_a_partial_one_leaves_the_rest() {
    let e = [a_pays_10000_equal("e1", "2026-12-01")];
    let full = in_currency(
        &settle_up(
            ["a", "b"],
            &e,
            &[settlement("s1", "2026-12-02", "b", "a", clp(5_000))],
        )
        .unwrap(),
        CLP,
    );
    assert_eq!(full.net, Net::Even);
    assert!(full.open_entries.is_empty());
    assert!(full.open_settlements.is_empty());

    let partial = in_currency(
        &settle_up(
            ["a", "b"],
            &e,
            &[settlement("s1", "2026-12-02", "b", "a", clp(2_000))],
        )
        .unwrap(),
        CLP,
    );
    assert_eq!(partial.net, owes("b", "a", clp(3_000)));
    assert_eq!(partial.open_entries, ids(&["e1"]));
    assert_eq!(partial.open_settlements, ids(&["s1"]));
}

#[test]
fn ac13_overpaying_flips_the_balance() {
    let c = in_currency(
        &settle_up(
            ["a", "b"],
            &[a_pays_10000_equal("e1", "2026-12-01")],
            &[settlement("s1", "2026-12-02", "b", "a", clp(7_000))],
        )
        .unwrap(),
        CLP,
    );
    assert_eq!(c.net, owes("a", "b", clp(2_000)));
}

#[test]
fn ac14_balances_are_per_currency_and_never_converted() {
    let entries = [
        a_pays_10000_equal("e1", "2026-12-01"),
        entry(
            "e2",
            "2026-12-02",
            "b",
            vec![share(a(), usd(1_000)), share(b(), usd(1_000))],
        ),
    ];
    let before = settle_up(["a", "b"], &entries, &[]).unwrap();
    assert_eq!(before.len(), 2);
    assert_eq!(in_currency(&before, USD).net, owes("a", "b", usd(1_000)));

    let after = settle_up(
        ["a", "b"],
        &entries,
        &[settlement("s1", "2026-12-03", "a", "b", usd(1_000))],
    )
    .unwrap();
    assert_eq!(in_currency(&after, USD).net, Net::Even);
    assert_eq!(in_currency(&after, CLP).net, owes("b", "a", clp(5_000)));
}

#[test]
fn ac15_open_items_restart_at_the_last_exact_zero() {
    let c = in_currency(
        &settle_up(
            ["a", "b"],
            &[
                a_pays_10000_equal("e1", "2026-12-01"),
                entry(
                    "e2",
                    "2026-12-03",
                    "a",
                    vec![share(a(), clp(1_000)), share(b(), clp(1_000))],
                ),
            ],
            &[settlement("s1", "2026-12-02", "b", "a", clp(5_000))],
        )
        .unwrap(),
        CLP,
    );
    assert_eq!(c.net, owes("b", "a", clp(1_000)));
    assert_eq!(c.open_entries, ids(&["e2"]));
    assert!(c.open_settlements.is_empty());
}

#[test]
fn ac16_external_shares_never_enter_settle_up() {
    let e = entry(
        "e1",
        "2026-12-01",
        "a",
        vec![
            share(a(), clp(5_000)),
            share(b(), clp(5_000)),
            share(friend(), clp(5_000)),
        ],
    );
    let c = in_currency(&settle_up(["a", "b"], &[e], &[]).unwrap(), CLP);
    assert_eq!(c.net, owes("b", "a", clp(5_000)));
}

#[test]
fn ac17_a_settlement_needs_two_members_personal_accounts_one_currency_and_a_positive_amount() {
    assert_eq!(
        validate_settlement(&personal("b"), &personal("a"), CLP, CLP, clp(1)),
        Ok(())
    );
    assert_eq!(
        validate_settlement(&personal("a"), &personal("a"), CLP, CLP, clp(1)),
        Err(ShareError::SettlementSameMember)
    );
    assert_eq!(
        validate_settlement(&Scope::Household, &personal("a"), CLP, CLP, clp(1)),
        Err(ShareError::SettlementNotPersonal)
    );
    assert_eq!(
        validate_settlement(&personal("b"), &Scope::Household, CLP, CLP, clp(1)),
        Err(ShareError::SettlementNotPersonal)
    );
    assert_eq!(
        validate_settlement(&personal("b"), &personal("a"), CLP, USD, clp(1)),
        Err(ShareError::CurrencyMismatch)
    );
    for amount in [0, -1] {
        assert_eq!(
            validate_settlement(&personal("b"), &personal("a"), CLP, CLP, clp(amount)),
            Err(ShareError::NotPositive)
        );
    }
}

// --- Properties -----------------------------------------------------------------------------

fn roster(n_members: usize, n_external: usize) -> Vec<Participant> {
    let mut v: Vec<Participant> = [a(), b()].into_iter().take(n_members).collect();
    v.extend((0..n_external).map(|i| Participant::External(format!("f{i}"))));
    v
}

proptest! {
    #[test]
    fn ac18_shares_always_sum_exactly_to_the_total(
        total in 1_000i64..1_000_000_000_000,
        n_members in 1usize..=2,
        n_external in 0usize..=4,
        weights in prop::collection::vec(1u64..100, 6),
        mode in 0u8..3,
    ) {
        let people = roster(n_members, n_external);
        let w = &weights[..people.len()];
        let input = match mode {
            0 => SplitInput::Equal(people.clone()),
            1 => {
                let bp = clp(10_000).allocate(w).unwrap();
                SplitInput::Percent(people.iter().cloned().zip(bp.iter().map(|m| m.minor as u32)).collect())
            }
            _ => {
                let parts = clp(total).allocate(w).unwrap();
                SplitInput::Fixed(people.iter().cloned().zip(parts).collect())
            }
        };
        // One person alone is not a split (D0 Q-10, F181): refused, never shared.
        if people.len() < 2 {
            prop_assert_eq!(
                split(clp(total), "a", &members(), &input).unwrap_err(),
                ShareError::NoSecondPerson
            );
            return Ok(());
        }
        let s = split(clp(total), "a", &members(), &input).unwrap();
        prop_assert_eq!(s.shares.len(), people.len());
        prop_assert_eq!(s.shares.iter().map(|x| x.amount.minor).sum::<i64>(), total);
        prop_assert_eq!(s.member_total.minor + s.external_total.minor, total);
        prop_assert!(s.shares.iter().all(|x| x.amount.minor >= 0));
    }

    #[test]
    fn ac19_settling_the_balance_zeroes_it_and_overpaying_flips_it(
        raw_entries in prop::collection::vec((any::<bool>(), 0i64..1_000_000, 0i64..1_000_000), 0..12),
        raw_settlements in prop::collection::vec((any::<bool>(), 1i64..1_000_000), 0..6),
        extra in 1i64..1_000_000,
    ) {
        let name = |first: bool| if first { "a" } else { "b" };
        let entries: Vec<SharedEntry> = raw_entries
            .iter()
            .enumerate()
            .map(|(i, &(a_pays, sa, sb))| {
                entry(&format!("e{i:02}"), "2026-12-01", name(a_pays),
                      vec![share(a(), clp(sa)), share(b(), clp(sb))])
            })
            .collect();
        let mut settlements: Vec<Settlement> = raw_settlements
            .iter()
            .enumerate()
            .map(|(i, &(a_pays, amt))| {
                settlement(&format!("s{i:02}"), "2026-12-02", name(a_pays), name(!a_pays), clp(amt))
            })
            .collect();

        let before = settle_up(["a", "b"], &entries, &settlements).unwrap();
        let (debtor, creditor, owed) = match before.iter().find(|c| c.currency == CLP).map(|c| c.net.clone()) {
            Some(Net::Owes { debtor, creditor, amount }) => (debtor, creditor, amount),
            _ => ("a".to_owned(), "b".to_owned(), clp(0)),
        };

        if owed.minor > 0 {
            settlements.push(settlement("t1", "2026-12-03", &debtor, &creditor, owed));
            let after = settle_up(["a", "b"], &entries, &settlements).unwrap();
            prop_assert_eq!(in_currency(&after, CLP).net, Net::Even);
        }

        settlements.push(settlement("t2", "2026-12-04", &debtor, &creditor, clp(extra)));
        let flipped = settle_up(["a", "b"], &entries, &settlements).unwrap();
        prop_assert_eq!(in_currency(&flipped, CLP).net, owes(&creditor, &debtor, clp(extra)));
    }
}

// --- Edge cases -----------------------------------------------------------------------------

#[test]
fn ac20_only_an_expense_from_a_personal_account_has_a_payer() {
    assert_eq!(
        payer_of(EntryKind::Expense, &personal("a")),
        Ok("a".to_owned())
    );
    assert_eq!(
        payer_of(EntryKind::Expense, &Scope::Household),
        Err(ShareError::HouseholdAccount)
    );
    // Settlements and opening balances classify as transfers (M1/DEC-4).
    for kind in [EntryKind::Income, EntryKind::Transfer, EntryKind::Mixed] {
        assert_eq!(
            payer_of(kind, &personal("a")),
            Err(ShareError::NotAnExpense),
            "{kind:?}"
        );
    }
}

#[test]
fn ac21_a_split_needs_a_positive_total_and_distinct_participants() {
    for total in [0, -5] {
        assert_eq!(
            split(
                clp(total),
                "a",
                &members(),
                &SplitInput::Equal(vec![a(), b()])
            ),
            Err(ShareError::NotPositive)
        );
    }
    assert_eq!(
        split(clp(100), "a", &members(), &SplitInput::Equal(vec![])),
        Err(ShareError::EmptySplit)
    );
    assert_eq!(
        split(
            clp(100),
            "a",
            &members(),
            &SplitInput::Equal(vec![a(), a()])
        ),
        Err(ShareError::DuplicateParticipant(a()))
    );
}

#[test]
fn ac22_unknown_members_are_refused_in_splits_and_settle_up() {
    let z = Participant::Member("z".to_owned());
    let unknown = Err(ShareError::UnknownMember("z".to_owned()));
    assert_eq!(
        split(
            clp(100),
            "a",
            &members(),
            &SplitInput::Equal(vec![a(), z.clone()])
        )
        .map(|_| ()),
        unknown.clone()
    );
    assert_eq!(
        split(
            clp(100),
            "z",
            &members(),
            &SplitInput::Equal(vec![a(), b()])
        )
        .map(|_| ()),
        unknown.clone()
    );

    assert_eq!(
        settle_up(
            ["a", "b"],
            &[entry("e1", "2026-12-01", "z", vec![share(a(), clp(1))])],
            &[]
        )
        .map(|_| ()),
        unknown.clone()
    );
    assert_eq!(
        settle_up(
            ["a", "b"],
            &[entry("e1", "2026-12-01", "a", vec![share(z, clp(1))])],
            &[]
        )
        .map(|_| ()),
        unknown.clone()
    );
    assert_eq!(
        settle_up(
            ["a", "b"],
            &[],
            &[settlement("s1", "2026-12-01", "a", "z", clp(1))]
        )
        .map(|_| ()),
        unknown
    );
}

#[test]
fn ac23_parts_are_never_negative_and_externals_never_zero() {
    let fixed = |parts: Vec<(Participant, Money)>| {
        split(clp(10_000), "a", &members(), &SplitInput::Fixed(parts))
    };
    assert_eq!(
        fixed(vec![(a(), clp(11_000)), (b(), clp(-1_000))]),
        Err(ShareError::NegativeShare(b()))
    );
    assert_eq!(
        fixed(vec![(a(), clp(10_000)), (friend(), clp(0))]),
        Err(ShareError::ExternalZero("f".to_owned()))
    );
    assert_eq!(
        split(
            clp(10_000),
            "a",
            &members(),
            &SplitInput::Percent(vec![(a(), 10_000), (friend(), 0)])
        ),
        Err(ShareError::ExternalZero("f".to_owned()))
    );
    // Contrast: a member with 0 in the same layout is allowed.
    let s = fixed(vec![(a(), clp(10_000)), (b(), clp(0))]).unwrap();
    assert_eq!(amounts(&s.shares), vec![(a(), 10_000), (b(), 0)]);
    assert_eq!(
        fixed(vec![(a(), clp(5_000)), (b(), usd(5_000))]),
        Err(ShareError::CurrencyMismatch)
    );
}

#[test]
fn ac24_editing_the_total_recomputes_equal_and_percent_and_refuses_stale_fixed() {
    let equal = SplitInput::Equal(vec![a(), b()]);
    let s = split(clp(12_001), "a", &members(), &equal).unwrap();
    assert_eq!(amounts(&s.shares), vec![(a(), 6_001), (b(), 6_000)]);

    let percent = SplitInput::Percent(vec![(a(), 3_000), (b(), 7_000)]);
    let s = split(clp(12_001), "a", &members(), &percent).unwrap();
    assert_eq!(amounts(&s.shares), vec![(a(), 3_600), (b(), 8_401)]);

    let fixed = SplitInput::Fixed(vec![(a(), clp(7_000)), (b(), clp(3_000))]);
    assert!(split(clp(10_000), "a", &members(), &fixed).is_ok());
    assert_eq!(
        split(clp(12_000), "a", &members(), &fixed),
        Err(ShareError::FixedMismatch {
            remainder: clp(2_000)
        })
    );
}

#[test]
fn ac25_sums_that_leave_i64_are_overflow_errors() {
    let overflow = Err(ShareError::Money(MoneyError::Overflow));
    assert_eq!(
        split(
            clp(10),
            "a",
            &members(),
            &SplitInput::Fixed(vec![(a(), clp(i64::MAX)), (b(), clp(1))])
        )
        .map(|_| ()),
        overflow.clone()
    );
    let big = |id: &str| entry(id, "2026-12-01", "a", vec![share(b(), clp(i64::MAX))]);
    assert_eq!(
        settle_up(["a", "b"], &[big("e1"), big("e2")], &[]).map(|_| ()),
        overflow
    );
}
