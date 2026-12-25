//! Acceptance tests of the rules slice (REQ-509) that need no database, from
//! `.workflow/brief.md`. Criteria are named by number.

use mrk_domain::recurring::Date;
use mrk_domain::rules::{
    CONDITIONS_MAX, Condition, Movement, PatternError, Rule, RuleCategory, RuleSet, RuleStatus,
    TextOp, check_pattern, proposal_texts,
};
use mrk_money::{Currency, Money};
use proptest::prelude::*;

fn date(s: &str) -> Date {
    s.parse().unwrap()
}

fn clp(minor: i64) -> Money {
    Money::new(minor, Currency::CLP.code)
}

fn paid<'a>(description: &'a str, minor: i64) -> Movement<'a> {
    Movement {
        description,
        amount: clp(minor),
        account_id: "checking",
        date: date("2026-12-10"),
    }
}

fn text(op: TextOp, text: &str) -> Condition {
    Condition::Text {
        op,
        text: text.into(),
    }
}

/// An active rule that gives the expense category `category`.
fn rule(id: &str, conditions: Vec<Condition>, category: &str) -> Rule {
    Rule {
        id: id.into(),
        is_active: true,
        conditions,
        category: Some(RuleCategory {
            id: category.into(),
            is_income: false,
        }),
        memo: None,
        status: None,
    }
}

fn holds(condition: Condition, movement: &Movement<'_>) -> bool {
    RuleSet::new(vec![rule("r", vec![condition], "health")])
        .decide(movement)
        .category
        .is_some()
}

#[test]
fn c03_the_first_match_decides_each_value_on_its_own() {
    let farmacia = || vec![text(TextOp::Contains, "farmacia")];
    let first = rule("first", farmacia(), "health");
    let mut second = rule("second", farmacia(), "other");
    second.memo = Some("receta".into());
    let mut third = rule("third", farmacia(), "third");
    third.memo = Some("otra".into());
    third.status = Some(RuleStatus::Pending);
    let mut off = rule("off", farmacia(), "off");
    off.is_active = false;

    let rules = RuleSet::new(vec![off, first, second, third]);
    let d = rules.decide(&paid("FARMACIA SUR 0123", -5_000));
    let category = d.category.map(|c| (c.rule_id, c.value));
    let memo = d.memo.map(|c| (c.rule_id, c.value));
    let status = d.status.map(|c| (c.rule_id, c.value));
    assert_eq!(category, Some(("first", "health")));
    assert_eq!(memo, Some(("second", "receta")));
    assert_eq!(status, Some(("third", RuleStatus::Pending)));

    let none = rules.decide(&paid("PANADERIA", -5_000));
    assert!(none.category.is_none() && none.memo.is_none() && none.status.is_none());
}

#[test]
fn c04_text_ignores_case_and_accents_except_in_an_expression() {
    let m = paid("Panadería  SAN JOSÉ 22", -1_000);
    for (op, value, expected) in [
        (TextOp::Contains, "san jose", true),
        (TextOp::Contains, "san pedro", false),
        (TextOp::StartsWith, "PANADERIA san", true),
        (TextOp::StartsWith, "san jose", false),
        (TextOp::Is, "panaderia san josé 22", true),
        (TextOp::Is, "panaderia san jose", false),
        (TextOp::Matches, r"JOSÉ \d+$", true),
        (TextOp::Matches, r"josé \d+$", false),
        (TextOp::Matches, r"JOSE \d+$", false),
        (TextOp::Matches, r"(?i)josé \d+$", true),
    ] {
        assert_eq!(holds(text(op, value), &m), expected, "{op:?} {value}");
    }
    let one_of =
        |values: &[&str]| Condition::TextOneOf(values.iter().map(|v| (*v).to_owned()).collect());
    assert!(holds(one_of(&["otra", "panaderia san jose 22"]), &m));
    assert!(!holds(one_of(&["otra", "panaderia"]), &m));

    // DEC-532: ñ is n in a description, on either side, but not in an expression.
    for (rule, description) in [
        ("compañía", "COMPANIA DE SEGUROS"),
        ("compania", "COMPAÑÍA DE SEGUROS"),
        ("compania", "COMPAN\u{303}IA DE SEGUROS"),
    ] {
        let m = paid(description, -1);
        for op in [TextOp::Contains, TextOp::StartsWith] {
            assert!(holds(text(op, rule), &m), "{op:?} {rule} {description}");
        }
        let whole = format!("{rule} de seguros");
        assert!(holds(text(TextOp::Is, &whole), &m), "{whole}");
        assert!(holds(one_of(&["otra", &whole]), &m), "{whole}");
    }
    let m = paid("COMPANIA", -1);
    assert!(!holds(text(TextOp::Matches, "COMPAÑIA"), &m));
}

#[test]
fn c05_every_condition_must_hold_and_ranges_include_both_ends() {
    let amount = |from, to| Condition::Amount {
        from: clp(from),
        to: clp(to),
    };
    for (minor, expected) in [
        (-4_999, false),
        (-5_000, true),
        (-20_000, true),
        (-20_001, false),
        (5_000, true),
    ] {
        let m = paid("X", minor);
        assert_eq!(holds(amount(5_000, 20_000), &m), expected, "{minor}");
    }
    let dollars = Movement {
        amount: Money::new(-10_000, Currency::USD.code),
        ..paid("X", 0)
    };
    assert!(!holds(amount(5_000, 20_000), &dollars));

    let days = || Condition::Date {
        from: date("2026-12-01"),
        to: date("2026-12-10"),
    };
    for (day, expected) in [
        ("2026-11-30", false),
        ("2026-12-01", true),
        ("2026-12-10", true),
        ("2026-12-11", false),
    ] {
        let m = Movement {
            date: date(day),
            ..paid("X", -1)
        };
        assert_eq!(holds(days(), &m), expected, "{day}");
    }

    let accounts = Condition::AccountOneOf(vec!["card".into(), "checking".into()]);
    assert!(holds(accounts, &paid("X", -1)));
    let accounts = Condition::AccountOneOf(vec!["card".into()]);
    assert!(!holds(accounts, &paid("X", -1)));

    let both = |last: Condition| {
        let r = rule("r", vec![text(TextOp::Is, "x"), days(), last], "health");
        RuleSet::new(vec![r])
            .decide(&paid("X", -5_000))
            .category
            .is_some()
    };
    assert!(both(amount(5_000, 5_000)));
    assert!(!both(amount(5_001, 6_000)));
    // Nothing to compare is not "everything matches".
    let empty = RuleSet::new(vec![rule("r", vec![], "health")]);
    assert!(empty.decide(&paid("X", -1)).category.is_none());
}

#[test]
fn c06_an_income_category_does_not_match_money_going_out() {
    let mut salary = rule("r", vec![text(TextOp::Contains, "pago")], "salary");
    salary.category = Some(RuleCategory {
        id: "salary".into(),
        is_income: true,
    });
    salary.memo = Some("sueldo".into());
    salary.status = Some(RuleStatus::Cleared);
    let rules = RuleSet::new(vec![salary]);
    let out = rules.decide(&paid("PAGO", -1_000));
    assert!(out.category.is_none() && out.memo.is_none() && out.status.is_none());
    let coming_in = rules.decide(&paid("PAGO", 1_000));
    assert!(coming_in.category.is_some_and(|c| c.value == "salary"));
    assert!(coming_in.memo.is_some() && coming_in.status.is_some());

    // An expense category fits money coming in: a refund.
    let expense = text(TextOp::Contains, "farmacia");
    assert!(holds(expense, &paid("DEVOLUCION FARMACIA", 1_000)));
}

#[test]
fn c40_an_expression_that_is_invalid_long_or_too_large_is_refused() {
    assert_eq!(check_pattern(r"^FARMACIA \w+ \d{4}$"), Ok(()));
    assert_eq!(check_pattern("(secreto"), Err(PatternError::Invalid));
    assert_eq!(check_pattern(&"a".repeat(200)), Ok(()));
    assert_eq!(check_pattern(&"a".repeat(201)), Err(PatternError::TooLong));
    assert_eq!(
        check_pattern(r"((\w{50}){50}){50}"),
        Err(PatternError::TooLarge)
    );
    let shown = PatternError::Invalid.to_string();
    assert!(!shown.contains("secreto"));
    // One that got in some other way matches nothing and breaks nothing.
    assert!(!holds(
        text(TextOp::Matches, "(secreto"),
        &paid("(secreto", -1)
    ));
}

proptest! {
    /// DEC-537: whatever is proposed finds the description it came from.
    #[test]
    fn c17_the_proposed_conditions_always_match_their_description(
        description in "([A-Za-zÁáÑñ0-9 .,/*&\u{301}\u{303}-]|COMPRA |12/05 |\\PC){1,80}"
    ) {
        let texts = proposal_texts(&description);
        prop_assert!((1..=CONDITIONS_MAX).contains(&texts.len()));
        // With nothing to compare, no "contains" matches: not even the whole text.
        prop_assume!(holds(text(TextOp::Contains, description.trim()), &paid(&description, -1)));
        for t in &texts {
            prop_assert!(holds(text(TextOp::Contains, t), &paid(&description, -1)), "{t:?}");
        }
        // Either the whole description, or pieces with a letter and no number.
        if texts != [description.trim()] {
            for t in &texts {
                prop_assert!(t.contains(char::is_alphabetic) && !t.contains(char::is_numeric));
            }
        }
    }

    #[test]
    fn c05_an_amount_range_never_looks_at_the_sign(minor in 0i64..100_000, from in 0i64..100_000, width in 0i64..50_000) {
        let range = || Condition::Amount { from: clp(from), to: clp(from + width) };
        let expected = (from..=from + width).contains(&minor);
        prop_assert_eq!(holds(range(), &paid("X", minor)), expected);
        prop_assert_eq!(holds(range(), &paid("X", -minor)), expected);
    }
}

/// DEC-537: one condition for each piece without a number, and nothing guessed.
#[test]
fn c17_each_piece_without_a_number_is_a_condition() {
    for (description, proposed) in [
        ("FARMACIA SUR 0123", vec!["FARMACIA SUR"]),
        ("COMPRA 1234 LIDER", vec!["COMPRA", "LIDER"]),
        (
            "TRANSFERENCIA RECIBIDA 12345678 ANA SOTO",
            vec!["TRANSFERENCIA RECIBIDA", "ANA SOTO"],
        ),
        // Months stay: they can be names.
        (
            "TRANSFERENCIA 12/05/2026 JULIO PEREZ",
            vec!["TRANSFERENCIA", "JULIO PEREZ"],
        ),
        ("ENEL 12  DICIEMBRE 2026", vec!["ENEL", "DICIEMBRE"]),
        ("  Panadería   San José - 22", vec!["Panadería   San José"]),
        ("PAGO 12 - ENEL - 2026 *SUR*", vec!["PAGO", "ENEL", "SUR"]),
        // Equal pieces once, whatever their case, accents and ñ; one without a letter, never.
        ("VIÑA 12 Vina 13 & 14 ENEL", vec!["VIÑA", "ENEL"]),
        ("MACHIN\u{303} 12", vec!["MACHIN"]),
        ("COMPRA LIDER 1234", vec!["COMPRA LIDER"]),
        ("COMPRA 1234 SUR", vec!["COMPRA", "SUR"]),
        // A mark the comparison drops is not a letter.
        ("\u{345} 12 LUNA", vec!["LUNA"]),
        // Nothing useful is left: the whole description.
        ("COMPRA 1234 BP", vec!["COMPRA 1234 BP"]),
        ("COMPRA 7ELEVEN", vec!["COMPRA 7ELEVEN"]),
        (
            "COMPRA 1234 CARGO/DÉBITO 99",
            vec!["COMPRA 1234 CARGO/DÉBITO 99"],
        ),
        (
            "TRANSFERENCIA 1234 CTA. CTE. 5678",
            vec!["TRANSFERENCIA 1234 CTA. CTE. 5678"],
        ),
        (
            "TRANSFER 1234 CHECKING ACCT 5678",
            vec!["TRANSFER 1234 CHECKING ACCT 5678"],
        ),
        ("AB12 X9", vec!["AB12 X9"]),
        (" 0012 ", vec!["0012"]),
        ("T 4412 889", vec!["T 4412 889"]),
        ("LUZ", vec!["LUZ"]),
        ("", vec![""]),
    ] {
        assert_eq!(proposal_texts(description), proposed, "{description}");
    }
}

#[test]
fn c17_more_pieces_than_a_rule_takes_propose_the_whole_description() {
    let pieces = |n: u8| {
        (0..n)
            .map(|i| format!("tienda{} 1", char::from(b'a' + i)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(proposal_texts(&pieces(20)).len(), 20);
    assert_eq!(proposal_texts(&pieces(21)), [pieces(21)]);
}

#[test]
fn c10_a_text_with_nothing_to_compare_matches_nothing() {
    for op in [TextOp::Contains, TextOp::StartsWith, TextOp::Is] {
        assert!(!holds(text(op, "\u{301}"), &paid("FARMACIA SUR", -1)));
    }
}
